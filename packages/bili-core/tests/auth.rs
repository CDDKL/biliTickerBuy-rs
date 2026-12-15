use bili_core::auth::*;
use bili_core::net::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer};
use serde_json::json;
use std::time::Duration;

fn setup() -> (MockServer, BiliClient) {
    let s = MockServer::start();
    let c = BiliClient::new(Endpoints::all(s.url()));
    (s, c)
}
fn tmpdir(name: &str) -> std::path::PathBuf {
    let d = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("btb-auth-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
const MS: Duration = Duration::from_millis(5);

// ---- ports of tests/test_login_account_defaults.py ----
#[test]
fn resolve_default_account_choice_prefers_active_uid() {
    let c = vec![
        "10001 - alpha (Lv6)".to_string(),
        "10002 - beta (Lv5)".to_string(),
    ];
    assert_eq!(
        resolve_default_account_choice(&c, Some("10002")).unwrap(),
        "10002 - beta (Lv5)"
    );
}
#[test]
fn resolve_default_account_choice_falls_back_to_first_choice() {
    let c = vec![
        "10001 - alpha (Lv6)".to_string(),
        "10002 - beta (Lv5)".to_string(),
    ];
    assert_eq!(
        resolve_default_account_choice(&c, Some("99999")),
        Some(&c[0])
    );
    assert_eq!(resolve_default_account_choice(&c, None), Some(&c[0]));
    assert_eq!(resolve_default_account_choice(&[], Some("10001")), None);
}

// ---- QR login e2e ----
#[test]
fn qr_login_success_after_waiting_states() {
    let (s, c) = setup();
    s.mock("GET", "/x/passport-login/web/qrcode/generate", vec![
        MockResponse::json(json!({"code": -1, "message": "busy"})),
        MockResponse::json(json!({"code": 0, "data": {"url": "https://example.invalid/qr", "qrcode_key": "KEY"}})),
    ]);
    let q = start_qr_login(&c, 3, MS).unwrap();
    assert_eq!(q.qrcode_key, "KEY");
    s.mock(
        "GET",
        "/x/passport-login/web/qrcode/poll",
        vec![
            MockResponse::json(json!({"code": 0, "data": {"code": 86101, "message": "未扫码"}})),
            MockResponse::json(json!({"code": 0, "data": {"code": 86090, "message": "已扫码"}})),
            MockResponse::json(json!({"code": 0, "data": {"code": 0, "message": ""}}))
                .header(
                    "Set-Cookie",
                    "SESSDATA=sess; Path=/; Expires=Wed, 21 Oct 2026 07:28:00 GMT",
                )
                .header("Set-Cookie", "bili_jct=csrf; Path=/"),
        ],
    );
    let r = poll_qr_login(&c, &q.qrcode_key, Duration::from_secs(5), MS).unwrap();
    let QrPollResult::Confirmed { cookies } = r else {
        panic!("{r:?}")
    };
    assert_eq!(cookie_value(&cookies, "SESSDATA"), Some("sess"));
    assert_eq!(cookie_value(&cookies, "bili_jct"), Some("csrf"));
    assert_eq!(
        s.requests_to("/x/passport-login/web/qrcode/poll")[0]
            .query_param("qrcode_key")
            .as_deref(),
        Some("KEY")
    );
}
#[test]
fn qr_generate_gives_up_after_retries() {
    let (s, c) = setup();
    s.mock(
        "GET",
        "/x/passport-login/web/qrcode/generate",
        vec![MockResponse::json(
            json!({"code": -412, "message": "请求被拦截"}),
        )],
    );
    let e = start_qr_login(&c, 2, MS).unwrap_err();
    assert_eq!(e.to_string(), "请求被拦截");
    assert_eq!(s.requests().len(), 2);
}
#[test]
fn qr_poll_expired_fails_and_timeout() {
    let (s, c) = setup();
    s.mock(
        "GET",
        "/x/passport-login/web/qrcode/poll",
        vec![MockResponse::json(
            json!({"code": 0, "data": {"code": 86038, "message": "二维码已失效"}}),
        )],
    );
    assert_eq!(
        poll_qr_login(&c, "K", Duration::from_secs(5), MS).unwrap(),
        QrPollResult::Failed {
            code: 86038,
            message: "二维码已失效".into()
        }
    );
    let (s, c) = setup();
    s.mock(
        "GET",
        "/x/passport-login/web/qrcode/poll",
        vec![MockResponse::json(
            json!({"code": 0, "data": {"code": 86101, "message": "未扫码"}}),
        )],
    );
    assert!(matches!(
        poll_qr_login(&c, "K", Duration::from_millis(50), MS).unwrap(),
        QrPollResult::Timeout { .. }
    ));
    assert!(poll_qr_login(&c, "", Duration::from_millis(50), MS).is_err());
}

// ---- cookie store / accounts ----
#[test]
fn add_account_fetches_nav_and_dedupes_by_uid() {
    let (s, c) = setup();
    s.mock("GET", "/x/web-interface/nav", vec![MockResponse::json(json!({"code": 0, "data": {
        "mid": 10001, "uname": "alpha", "face": "f", "level_info": {"current_level": 6}, "vipStatus": 1, "money": 12.5}}))]);
    let dir = tmpdir("acct");
    let m = CookieManager::new(KvStore::open(dir.join("cookies.json")).unwrap());
    let ck = vec![Cookie {
        name: "SESSDATA".into(),
        value: "x".into(),
    }];
    let a = m.add_account(&c, ck.clone()).unwrap();
    assert_eq!(
        (a.uid.as_str(), a.name.as_str(), a.level, a.is_vip, a.coins),
        ("10001", "alpha", 6, true, 12.5)
    );
    m.add_account(&c, ck.clone()).unwrap();
    assert_eq!(m.get_accounts().len(), 1);
    assert_eq!(s.requests()[0].header("cookie"), Some("SESSDATA=x"));
    assert_eq!(account_choice(&a), "10001 - alpha (Lv6)");
    // persisted in TinyDB layout and readable again
    let m2 = CookieManager::new(KvStore::open(dir.join("cookies.json")).unwrap());
    assert_eq!(m2.find_by_uid("10001").unwrap().name, "alpha");
    m2.switch_account("10001").unwrap();
    assert_eq!(m2.get_cookies_str().unwrap(), "SESSDATA=x");
    m2.remove_account("10001").unwrap();
    assert!(m2.get_accounts().is_empty());
    let raw: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("cookies.json")).unwrap()).unwrap();
    assert!(raw["_default"]
        .as_object()
        .unwrap()
        .values()
        .any(|d| d["key"] == "accounts"));
}
#[test]
fn not_logged_in_and_username_fallback() {
    let (s, c) = setup();
    let m = CookieManager::new(KvStore::memory());
    assert!(matches!(m.get_cookies(false), Err(AuthError::NotLoggedIn)));
    assert!(m.get_cookies(true).unwrap().is_empty());
    s.mock(
        "GET",
        "/x/web-interface/nav",
        vec![MockResponse::json(
            json!({"code": -101, "data": {"isLogin": false}}),
        )],
    );
    assert_eq!(fetch_username(&c, &[]), "Not login");
}
#[test]
fn kvstore_roundtrip_and_typed_getters() {
    let dir = tmpdir("kv");
    let p = dir.join("config.json");
    let kv = KvStore::open(&p).unwrap();
    kv.insert("phone", json!("138")).unwrap();
    kv.insert("flag", json!("yes")).unwrap();
    kv.insert("n", json!("7")).unwrap();
    assert!(kv.get_as_bool("flag", false));
    assert_eq!(kv.get_as_int("n", 0), 7);
    assert_eq!(kv.get_as_int("missing", 3), 3);
    kv.insert("phone", json!("139")).unwrap();
    assert_eq!(KvStore::open(&p).unwrap().get("phone"), Some(json!("139")));
    kv.remove("phone").unwrap();
    assert!(KvStore::open(&p).unwrap().get("phone").is_none());
}
#[test]
fn kvstore_rejects_invalid_file() {
    let dir = tmpdir("kvbad");
    let p = dir.join("config.json");
    std::fs::write(&p, "{not json").unwrap();
    assert!(KvStore::open(&p).is_err());
    std::fs::write(&p, r#"{"phone": "138"}"#).unwrap();
    assert!(KvStore::open(&p).is_err());
}
#[test]
fn parses_set_cookie_with_expires_commas() {
    let c = parse_cookie_list(
        "SESSDATA=abc; Path=/; Expires=Wed, 21 Oct 2026 07:28:00 GMT,bili_jct=xyz; Path=/",
    );
    assert_eq!(cookies_header(&c), "SESSDATA=abc; bili_jct=xyz");
    assert!(parse_cookie_list("").is_empty());
}
