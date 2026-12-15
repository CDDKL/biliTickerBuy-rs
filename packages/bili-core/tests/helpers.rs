//! Ports of tests/test_buy_prepare_token.py, test_buy_reprepare_reason.py,
//! test_buy_time_sync.py, test_payment_result_fields.py, test_page_gate.py + extras.
use base64::Engine;
use bili_core::engine::ctoken::*;
use bili_core::engine::helpers::*;
use bili_core::engine::page_gate::*;
use bili_core::engine::payment::*;
use bili_core::net::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer};
use serde_json::{json, Value};
use std::cell::Cell;
use std::time::Duration;

// ---- test_buy_prepare_token.py ----
#[test]
fn extract_prepare_token_returns_none_when_missing() {
    assert_eq!(extract_prepare_token(None), None);
    for v in [
        json!({}),
        json!({"data": null}),
        json!({"data": {}}),
        json!({"data": {"token": null}}),
        json!({"data": {"token": "   "}}),
    ] {
        assert_eq!(extract_prepare_token(Some(&v)), None, "{v}");
    }
}
#[test]
fn extract_prepare_token_returns_string_when_present() {
    assert_eq!(
        extract_prepare_token(Some(&json!({"data": {"token": "abc"}}))).as_deref(),
        Some("abc")
    );
    assert_eq!(
        extract_prepare_token(Some(&json!({"data": {"token": "  abc  "}}))).as_deref(),
        Some("abc")
    );
}

// ---- test_buy_reprepare_reason.py ----
#[test]
fn format_reprepare_reason_includes_cause() {
    assert_eq!(
        format_reprepare_reason("token过期"),
        "重新准备订单，原因：token过期"
    );
}

// ---- test_buy_time_sync.py ----
#[test]
fn prepare_create_request_uses_calibrated_timestamp() {
    let t = json!({"project_id": 1, "screen_id": 2, "sku_id": 3, "count": 1, "order_type": 1, "buyer_info": [],
        "sale_start": "2026-01-01 12:00:00", "username": "user", "detail": "detail"});
    let (url, p) = prepare_create_request(
        "http://h",
        t.as_object().unwrap(),
        "order-token",
        1234567890,
        "fake-ctoken",
        Some(&json!({"data": {}})),
    );
    assert!(url.contains("/api/ticket/order/createV2?project_id=1"));
    assert_eq!(p["timestamp"], 1234567890);
    assert_eq!(p["ctoken"], "fake-ctoken");
    for k in ["sale_start", "username", "detail"] {
        assert!(p.get(k).is_none());
    }
    assert_eq!(p["token"], "order-token");
    assert_eq!(p["again"], 1);
}

struct FakeClock {
    now: Cell<f64>,
    perf: Cell<f64>,
    step_now: f64,
    step_perf: f64,
}
impl FakeClock {
    fn new(step_now: f64, step_perf: f64) -> Self {
        Self {
            now: Cell::new(0.0),
            perf: Cell::new(-step_perf),
            step_now,
            step_perf,
        }
    }
}
impl WaitClock for FakeClock {
    fn countdown_now(&self) -> f64 {
        self.now.set(self.now.get() + self.step_now);
        self.now.get()
    }
    fn perf_counter(&self) -> f64 {
        self.perf.set(self.perf.get() + self.step_perf);
        self.perf.get()
    }
    fn sleep(&self, _: Duration) {}
}

fn collect(
    clock: &dyn WaitClock,
    start: &str,
    warm: Option<&mut dyn FnMut() -> Result<Vec<String>, String>>,
    check: Option<PageCheck>,
    o: WaitOptions,
) -> (Result<bool, String>, Vec<WaitEvent>) {
    let mut ev = vec![];
    let r = wait_until_start(clock, start, warm, check, &o, &mut |e| ev.push(e));
    (r, ev)
}

#[test]
fn wait_until_start_reports_warmup_failure_without_raising() {
    let clock = FakeClock::new(1.0, 1.0);
    let mut warm =
        || -> Result<Vec<String>, String> { Err("failed to fetch project detail".into()) };
    let (r, ev) = collect(
        &clock,
        "1970-01-01 08:00:04",
        Some(&mut warm),
        None,
        WaitOptions::default(),
    );
    assert_eq!(r, Ok(true));
    assert!(ev.iter().any(|e| e
        .message
        .as_deref()
        .unwrap_or("")
        .contains("failed to fetch project detail")));
}

// ---- test_page_gate.py ----
const MOBILE: &str = "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?id=1002606";
#[test]
fn normalize_given_mobile_ticket_link_removes_tracking_parameters() {
    let src = "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?from=newhomepage&id=1002606&msource=bilibiliapp&share_source=WEIXIN#themeType=2";
    assert_eq!(
        normalize_mobile_ticket_page_url("https://mall.bilibili.com", src).unwrap(),
        MOBILE
    );
}
#[test]
fn normalize_desktop_ticket_link_to_mobile_page() {
    assert_eq!(
        normalize_mobile_ticket_page_url(
            "https://mall.bilibili.com",
            "https://show.bilibili.com/platform/detail.html?id=1002606"
        )
        .unwrap(),
        MOBILE
    );
}
#[test]
fn normalize_rejects_bad_links() {
    let m = "https://mall.bilibili.com";
    assert!(normalize_mobile_ticket_page_url(m, "show.bilibili.com/x?id=1").is_err());
    assert!(normalize_mobile_ticket_page_url(m, "https://evil.example/detail.html?id=1").is_err());
    assert!(normalize_mobile_ticket_page_url(m, "https://show.bilibili.com/detail.html").is_err());
    assert_eq!(normalize_mobile_ticket_page_url(m, "  ").unwrap(), "");
    assert_eq!(
        normalize_mobile_ticket_page_url(m, "https://show.bilibili.com/d?project_id=7").unwrap(),
        format!("{m}/neul-next/ticket-renovation/detail.html?id=7")
    );
}

fn mock_client() -> (MockServer, BiliClient) {
    let s = MockServer::start();
    let c = BiliClient::new(Endpoints::all(s.url()));
    (s, c)
}
const PAGE: &str = "/neul-next/ticket-renovation/detail.html";

#[test]
fn page_check_uses_mobile_page_and_detects_immediate_buy_button() {
    let (s, c) = mock_client();
    s.mock(
        "GET",
        PAGE,
        vec![MockResponse::text(200, "<button>立即购买</button>")],
    );
    let r = check_ticket_page_availability(
        &c,
        "SESSDATA=session-cookie",
        &format!("{}{PAGE}?id=1002606", s.url()),
    );
    assert!(r.ready);
    assert_eq!(r.matched_text.as_deref(), Some("立即购买"));
    let req = &s.requests()[0];
    assert_eq!(req.query_param("id").as_deref(), Some("1002606"));
    assert_eq!(req.header("user-agent"), Some(MOBILE_USER_AGENT));
    assert_eq!(req.header("cookie"), Some("SESSDATA=session-cookie"));
}
#[test]
fn page_check_uses_mobile_page_state_when_html_is_a_client_shell() {
    let (s, c) = mock_client();
    s.mock(
        "GET",
        PAGE,
        vec![MockResponse::text(200, "<div id=app></div>")],
    );
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(
            json!({"data": {"canClick": true, "isSale": 1}}),
        )],
    );
    let r = check_ticket_page_availability(&c, "", &format!("{}{PAGE}?id=1002606", s.url()));
    assert!(r.ready);
    assert_eq!(r.matched_text.as_deref(), Some("立即购票（页面状态）"));
    let st = &s.requests_to("/mall-search-items/items_detail/info")[0];
    assert_eq!(
        serde_json::from_str::<Value>(&st.body).unwrap(),
        json!({"itemsId": 1002606, "itemsDetailPageType": 3})
    );
}
#[test]
fn page_check_not_ready_and_error_paths() {
    let (s, c) = mock_client();
    s.mock(
        "GET",
        PAGE,
        vec![MockResponse::text(200, "<div id=app></div>")],
    );
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![
            MockResponse::json(json!({"code": -404, "message": "啥都木有", "data": null})),
            MockResponse::json(json!({"data": {"canClick": false}})),
        ],
    );
    let u = format!("{}{PAGE}?id=5", s.url());
    let r = check_ticket_page_availability(&c, "", &u);
    assert!(!r.ready);
    assert!(
        r.message()
            .contains("购票页状态响应缺少 data（code=-404, message=啥都木有）"),
        "{}",
        r.message()
    );
    let r = check_ticket_page_availability(&c, "", &u);
    assert!(!r.ready && r.error.is_none());
    assert_eq!(r.message(), "购票页校验：尚未检测到「立即购票」。");
    let (s2, c2) = mock_client();
    s2.mock("GET", PAGE, vec![MockResponse::status(500)]);
    assert!(
        check_ticket_page_availability(&c2, "", &format!("{}{PAGE}?id=5", s2.url()))
            .error
            .is_some()
    );
}
#[test]
fn no_start_time_waits_for_the_button_before_returning() {
    let clock = FakeClock::new(0.0, 0.0);
    let mut seq = vec![false, true].into_iter();
    let mut check = || -> Result<(bool, String), String> {
        let r = seq.next().unwrap();
        Ok((
            r,
            if r {
                "购票页校验：检测到「立即购票」。".into()
            } else {
                "未".into()
            },
        ))
    };
    let (r, ev) = collect(
        &clock,
        "",
        None,
        Some(&mut check),
        WaitOptions {
            page_timeout_seconds: 10.0,
            page_poll_interval_seconds: 0.1,
            ..Default::default()
        },
    );
    assert_eq!(r, Ok(true));
    assert!(!ev.iter().any(|e| e.page_gate_timeout));
    assert!(ev
        .iter()
        .any(|e| e.message.as_deref().unwrap_or("").contains("检测到")));
}
#[test]
fn page_gate_timeout_prevents_the_buy_flow_from_continuing() {
    let clock = FakeClock::new(0.0, 0.6);
    let mut check = || -> Result<(bool, String), String> { Ok((false, "no".into())) };
    let (r, ev) = collect(
        &clock,
        "",
        None,
        Some(&mut check),
        WaitOptions {
            page_timeout_seconds: 1.0,
            page_poll_interval_seconds: 0.1,
            ..Default::default()
        },
    );
    assert_eq!(r, Ok(false));
    assert!(ev.iter().any(|e| e.page_gate_timeout));
}
#[test]
fn page_check_error_keeps_waiting_and_bad_start_time_errors() {
    let clock = FakeClock::new(0.0, 0.6);
    let mut check = || -> Result<(bool, String), String> { Err("boom".into()) };
    let (_, ev) = collect(
        &clock,
        "",
        None,
        Some(&mut check),
        WaitOptions {
            page_timeout_seconds: 1.0,
            ..Default::default()
        },
    );
    assert!(ev
        .iter()
        .any(|e| e.message.as_deref() == Some("购票页校验请求失败，继续等待：boom")));
    let (r, _) = collect(&clock, "tomorrow", None, None, WaitOptions::default());
    assert!(r.unwrap_err().contains("无法解析抢票时间"));
}

// ---- test_payment_result_fields.py ----
#[test]
fn build_payment_result_contains_order_and_code_urls() {
    let (s, c) = mock_client();
    s.mock(
        "GET",
        "/api/ticket/order/getPayParam",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "weixin://wxpay/bizpayurl?pr=example"}}),
        )],
    );
    let r = build_payment_result(&c, &json!(12345)).unwrap();
    assert_eq!(r.order_id, json!(12345));
    assert!(r
        .order_detail_url
        .ends_with("/platform/orderDetail.html?order_id=12345"));
    assert_eq!(
        r.payment_code_url.as_deref(),
        Some("weixin://wxpay/bizpayurl?pr=example")
    );
    assert_eq!(r.payment_qr_url, r.order_detail_url);
    assert_eq!(
        s.requests()[0].query_param("order_id").as_deref(),
        Some("12345")
    );
}
#[test]
fn build_payment_result_with_fallback_keeps_order_detail_url() {
    let (s, c) = mock_client();
    s.mock(
        "GET",
        "/api/ticket/order/getPayParam",
        vec![MockResponse::json(
            json!({"errno": 100001, "msg": "无需支付"}),
        )],
    );
    let (r, err) = build_payment_result_with_fallback(&c, &json!(12345));
    assert!(err.is_some());
    assert_eq!(r, build_order_detail_payment_result(s.url(), &json!(12345)));
    assert!(r.payment_code_url.is_none());
}
#[test]
fn payment_result_serializes_ui_fields() {
    // replaces test_collect_payment_fields_from_event_reads_new_fields: the UI reads these JSON keys
    let r = build_order_detail_payment_result("https://show.bilibili.com", &json!(12345));
    let v = serde_json::to_value(&r).unwrap();
    assert_eq!(
        v,
        json!({"order_id": 12345, "order_detail_url": "https://show.bilibili.com/platform/orderDetail.html?order_id=12345",
        "payment_code_url": null, "payment_qr_url": "https://show.bilibili.com/platform/orderDetail.html?order_id=12345"})
    );
}

// ---- supplementary: ctoken, rules, formatting ----
fn decode(t: &str) -> Vec<u8> {
    base64::engine::general_purpose::STANDARD.decode(t).unwrap()
}
#[test]
fn ctoken_layout_matches_python() {
    let f = CtokenFields {
        m1: 1,
        touchend: 2,
        m2: 3,
        visibilitychange: 4,
        m3: 5,
        m4: 6,
        open_window: 7,
        m5: 8,
        timer: 0x0102,
        timediff: 3.9,
        m6: 9,
        m7: 10,
        m8: 11,
        m9: 300,
        beforeunload: 12,
    };
    let b = decode(&generate_ctoken(f));
    assert_eq!(
        b,
        vec![
            1, 0, 2, 0, 3, 0, 4, 0, 5, 0, 6, 0, 12, 0, 8, 0, 1, 0, 2, 0, 0, 0, 3, 0, 9, 0, 10, 0,
            11, 0, 0xff, 0
        ]
    );
    let b = decode(&generate_ctoken(CtokenFields {
        timer: 70000,
        beforeunload: -1,
        open_window: 7,
        ..f
    }));
    assert_eq!(&b[12..13], &[7]); // beforeunload falls back to openWindow
    assert_eq!(&b[16..20], &[0xff, 0, 0xff, 0]); // timer overflow
    let b = decode(&generate_ctoken(CtokenFields::default()));
    assert_eq!(b.len(), 32);
    assert_eq!(b[0], 0xff); // -1 → 0xff
    assert!((30..=50).contains(&b[2]));
}
#[test]
fn ctoken_state_snapshot_and_sim() {
    let w = BrowserWindowState {
        scroll_x: 0,
        scroll_y: 0,
        inner_width: 1900,
        inner_height: 900,
        outer_width: 1920,
        outer_height: 1000,
        screen_x: 0,
        screen_y: 0,
        screen_width: 1920,
        screen_height: 1080,
        screen_avail_width: 1920,
        screen_avail_height: 1040,
    };
    let s = init_ctoken_state(w, 5, 140, 76, 4.0, 10_000, 10_000);
    assert_eq!(s.created_at_ms, 10_000);
    let snap = s.snapshot(13_500);
    assert_eq!(snap.fields.timer, s.base_timer + 3);
    assert!((snap.fields.timediff - 3.5).abs() < 1e-9);
    let sim = sim_ctoken_state(&s, 15_000);
    assert_eq!(sim.fields.timer, s.base_timer + 5);
    assert_eq!(sim.fields.m1, s.fields.m1);
    assert!(sim.fields.touchend - s.fields.touchend <= 2);
    assert_eq!(decode(&sim.generate_create_ctoken()).len(), 32);
    let bw = generate_browser_window_state();
    assert!(bw.inner_width >= 320 && bw.outer_width <= bw.screen_avail_width);
}
#[test]
fn terminal_rules_success_and_order_id() {
    assert!(
        create_order_terminal_rule(100048)
            .unwrap()
            .expose_payment_url
    );
    assert!(
        create_order_terminal_rule(100003).is_some()
            && create_order_terminal_rule(100079).is_some()
    );
    assert!(create_order_terminal_rule(100009).is_none());
    assert!(is_create_success(&json!({"msg": ""}), 0));
    assert!(!is_create_success(&json!({"msg": "defaultBBR"}), 0));
    assert!(!is_create_success(&json!({}), 3));
    assert_eq!(
        extract_order_id(Some(&json!({"data": {"orderId": 9}}))),
        Some(json!(9))
    );
    for v in [
        json!({"data": {"orderId": 0}}),
        json!({"data": {"orderId": ""}}),
        json!({"data": null}),
        json!({}),
    ] {
        assert_eq!(extract_order_id(Some(&v)), None);
    }
}
#[test]
fn retry_and_status_formatting() {
    let mut o = RetryOutcome::default();
    assert_eq!(format_retry_reason(&o), "最后一次失败原因未知");
    o.set_response(100009, json!({"errno": 100009}));
    assert_eq!(
        format_retry_reason(&o),
        r#"最后一次返回: [100009](库存不足) | {"errno":100009}"#
    );
    o.set_exception("timeout");
    assert_eq!(format_retry_reason(&o), "最后一次异常: timeout");
    assert_eq!(
        format_status_result("订单准备结果", &json!({"errno": 0})),
        "订单准备结果: [0] 成功"
    );
    assert_eq!(
        format_status_result("p", &json!({"code": 7, "msg": "x"})),
        "p: [7] x"
    );
    assert_eq!(
        summarize_non_json_response("创建订单接口", 412, None),
        "创建订单接口触发 412 风控"
    );
    assert_eq!(
        summarize_non_json_response("a", 200, Some("text/html")),
        "a返回了非 JSON 响应（text/html）"
    );
    assert_eq!(normalize_prepare_ptoken(Some("ab==")), "ab");
}
#[test]
fn time_parsing_and_countdown() {
    assert_eq!(parse_beijing_time("1970-01-01 08:00:04"), Some(4));
    assert_eq!(parse_beijing_time("2026-10-12T20:00"), Some(1791806400));
    assert_eq!(parse_beijing_time("2026-13-01 00:00"), None);
    assert_eq!(format_countdown(3661.2), "01:01:02");
    assert_eq!(format_countdown(90000.0), "1天01:00:00");
}
#[test]
fn token_payload_shape() {
    let t = json!({"project_id": "1", "screen_id": 2, "sku_id": 3, "count": 2, "buyer_info": [{"id": 1}], "_prepare_buyer_info": [{"id": 9}]});
    let p = build_token_payload(t.as_object().unwrap());
    assert_eq!(p["project_id"], 1);
    assert_eq!(p["order_type"], 1);
    assert_eq!(p["buyer_info"], json!([{"id": 9}]));
    assert_eq!(p["requestSource"], "neul-next");
}
