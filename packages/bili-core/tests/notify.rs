//! Ports of tests/test_notifier_*.py (sync send, telegram, config params, join_all) + extras.
use bili_core::notify::*;
use bili_testkit::{MockResponse, MockServer};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn mgr(s: &MockServer) -> NotifierManager {
    NotifierManager::new(
        NotifyEndpoints::all(s.url()),
        (Duration::from_secs(2), Duration::from_secs(2)),
    )
}
fn body(s: &MockServer, p: &str) -> Value {
    serde_json::from_str(&s.requests_to(p)[0].body).unwrap()
}

#[test]
fn send_once_sync_succeeds_first_try() {
    let s = MockServer::start();
    s.mock("POST", "/K.send", vec![MockResponse::json("{}")]);
    let mut m = mgr(&s);
    m.register("sc", Channel::ServerChanTurbo { token: "K".into() });
    assert!(m.send_once_sync("sc", "t", "m", 3, 0.0));
    assert_eq!(s.requests().len(), 1);
    assert_eq!(body(&s, "/K.send"), json!({"desp": "m", "title": "t"}));
}
#[test]
fn send_once_sync_retries_then_succeeds() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/send",
        vec![
            MockResponse::status(500),
            MockResponse::status(502),
            MockResponse::json("{}"),
        ],
    );
    let mut m = mgr(&s);
    m.register("pp", Channel::PushPlus { token: "T".into() });
    assert!(m.send_once_sync("pp", "t", "m", 3, 0.0));
    assert_eq!(s.requests().len(), 3);
    assert_eq!(
        body(&s, "/send"),
        json!({"token": "T", "content": "m", "title": "t"})
    );
}
#[test]
fn send_once_sync_exhausts_retries_and_fails() {
    let s = MockServer::start();
    s.mock("POST", "/send", vec![MockResponse::status(500)]);
    let mut m = mgr(&s);
    m.register("pp", Channel::PushPlus { token: "T".into() });
    let t = Instant::now();
    assert!(!m.send_once_sync("pp", "t", "m", 3, 0.01));
    assert_eq!(s.requests().len(), 3);
    assert!(t.elapsed() >= Duration::from_millis(30)); // 0.01 + 0.02 backoff
    assert!(!m.send_once_sync("missing", "t", "m", 1, 0.0));
}
#[test]
fn send_all_sync_all_success_all_fail_partial_and_none() {
    let s = MockServer::start();
    s.mock("POST", "/ok/t/m", vec![MockResponse::json("{}")]);
    s.mock("POST", "/sc3", vec![MockResponse::status(404)]);
    let mut m = mgr(&s);
    assert!(m.send_all_sync("t", "m", 1, 0.0).is_empty());
    m.register("Bark", Channel::Bark { token: "ok".into() });
    assert_eq!(
        m.send_all_sync("t", "m", 1, 0.0),
        vec![("Bark".into(), true)]
    );
    m.register(
        "ServerChan3",
        Channel::ServerChan3 {
            api_url: format!("{}/sc3", s.url()),
        },
    );
    assert_eq!(
        m.send_all_sync("t", "m", 2, 0.0),
        vec![("Bark".into(), true), ("ServerChan3".into(), false)]
    );
    let mut f = mgr(&s);
    f.register(
        "ServerChan3",
        Channel::ServerChan3 {
            api_url: format!("{}/sc3", s.url()),
        },
    );
    assert_eq!(
        f.send_all_sync("t", "m", 1, 0.0),
        vec![("ServerChan3".into(), false)]
    );
}
#[test]
fn bark_custom_server_and_payload() {
    let s = MockServer::start();
    s.mock("POST", "/custom/t/m", vec![MockResponse::json("{}")]);
    let mut m = mgr(&s);
    m.register(
        "Bark",
        Channel::Bark {
            token: format!("{}/custom/", s.url()),
        },
    );
    assert!(m.send_once_sync("Bark", "t", "m", 1, 0.0));
    let b = body(&s, "/custom/t/m");
    assert_eq!(b["level"], "critical");
    assert_eq!(b["group"], "biliTickerBuy");
}
#[test]
fn telegram_payload_and_timeout() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/botB/sendMessage",
        vec![MockResponse::json(json!({"ok": true}))],
    );
    let mut m = mgr(&s);
    m.register(
        "Telegram",
        Channel::Telegram {
            bot_token: "B".into(),
            chat_id: "42".into(),
        },
    );
    assert!(m.send_once_sync("Telegram", "T", "M", 1, 0.0));
    assert_eq!(
        body(&s, "/botB/sendMessage"),
        json!({"chat_id": "42", "text": "<b>T</b>\n\nM", "parse_mode": "HTML"})
    );
}
#[test]
fn ntfy_headers_auth_and_ascii_title() {
    let s = MockServer::start();
    s.mock("POST", "/topic", vec![MockResponse::json("{}")]);
    let mut m = mgr(&s);
    m.register(
        "Ntfy",
        Channel::Ntfy {
            url: format!("{}/topic", s.url()),
            username: "u".into(),
            password: "p".into(),
        },
    );
    assert!(m.send_once_sync("Ntfy", "抢票成功", "内容", 1, 0.0));
    let r = &s.requests_to("/topic")[0];
    assert_eq!(r.header("title"), Some("Bili Ticket Notification"));
    assert_eq!(r.header("priority"), Some("5"));
    assert_eq!(r.header("authorization"), Some("Basic dTpw"));
    assert_eq!(r.body, "内容");
}
#[test]
fn meow_checks_status_field() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/nick",
        vec![
            MockResponse::json(json!({"status": 500})),
            MockResponse::json(json!({"status": 200})),
        ],
    );
    let mut m = mgr(&s);
    m.register(
        "MeoW",
        Channel::MeoW {
            nickname: "/nick/".into(),
        },
    );
    assert!(!m.send_once_sync("MeoW", "t", "m", 1, 0.0));
    assert!(m.send_once_sync("MeoW", "t", "m", 1, 0.0));
    assert_eq!(body(&s, "/nick"), json!({"title": "t", "msg": "m"}));
}
#[test]
fn config_defaults_timeouts_and_registration() {
    let d = NotifierConfig::default();
    assert_eq!(
        d.timeout(),
        (Duration::from_secs(5), Duration::from_secs(10))
    );
    assert_eq!(d.retry_params(), (3, 0.5));
    let c: NotifierConfig = serde_json::from_value(json!({"serverchanKey": "k", "barkToken": "b", "ntfyUrl": "http://127.0.0.1:9/t",
        "telegramBotToken": "x", "telegramChatId": "", "notifyConnectTimeout": -1, "notifyReadTimeout": 2.5, "notifyRetries": 0})).unwrap();
    assert_eq!(
        c.timeout(),
        (Duration::from_secs(5), Duration::from_secs_f64(2.5))
    );
    assert_eq!(c.retry_params().0, 1);
    let m = NotifierManager::from_config(&c, NotifyEndpoints::default());
    assert_eq!(m.names(), vec!["ServerChanTurbo", "Bark", "Ntfy"]); // telegram needs chat id
    assert_eq!(NotifyEndpoints::default().bark, "https://api.day.app");
}
#[test]
fn join_all_waits_for_push_and_times_out() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/send",
        vec![MockResponse::status(500), MockResponse::json("{}")],
    );
    let mut m = mgr(&s);
    assert!(m.join_all(Duration::from_millis(10))); // no notifiers → immediate
    m.register("pp", Channel::PushPlus { token: "T".into() });
    m.start_all("t", "c", Duration::from_millis(50), Duration::from_secs(5));
    assert!(m.join_all(Duration::from_secs(5)));
    assert_eq!(s.requests().len(), 2);
    assert!(
        serde_json::from_str::<Value>(&s.requests()[0].body).unwrap()["content"]
            .as_str()
            .unwrap()
            .starts_with("c [#1, 剩余")
    );

    let s2 = MockServer::start();
    s2.mock("POST", "/send", vec![MockResponse::status(500)]);
    let mut m2 = mgr(&s2);
    m2.register("pp", Channel::PushPlus { token: "T".into() });
    m2.start_all(
        "t",
        "c",
        Duration::from_millis(100),
        Duration::from_secs(30),
    );
    let t = Instant::now();
    assert!(!m2.join_all(Duration::from_millis(150)));
    assert!(t.elapsed() < Duration::from_secs(2));
    m2.stop_all();
    assert!(m2.join_all(Duration::from_secs(2)));
}
