//! End-to-end buy flow against a wiremock server on 127.0.0.1 that simulates
//! show.bilibili.com / mall.bilibili.com. No real network access.
use bili_http::{BiliClient, Endpoints};
use bili_purchase::page_gate::WaitClock;
use bili_purchase::*;
use bili_testkit::{MockResponse, MockServer};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const PREPARE: &str = "/api/ticket/order/prepare";
const CREATE: &str = "/api/ticket/order/createV2";
const PAY: &str = "/api/ticket/order/getPayParam";

struct Clock(Instant);
impl WaitClock for Clock {
    fn countdown_now(&self) -> f64 {
        1_000.0 + self.0.elapsed().as_secs_f64()
    }
    fn perf_counter(&self) -> f64 {
        self.0.elapsed().as_secs_f64()
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d.min(Duration::from_millis(5)))
    }
}

fn tickets() -> Value {
    json!({"project_id": 1002606, "screen_id": 2, "sku_id": 3, "count": 1, "order_type": 1, "pay_money": 100,
        "buyer_info": [{"id": 1, "name": "张三"}], "deliver_info": {"name": "张三"}, "detail": "BW 2026",
        "username": "alpha", "cookies": [{"name": "SESSDATA", "value": "sess"}]})
}
fn opts() -> BuyOptions {
    BuyOptions {
        retry_limit: 5,
        batch_size: 2,
        request_interval: Duration::ZERO,
        rate_limit_delay: Duration::ZERO,
        max_rounds: Some(3),
        stock_retry_interval: Duration::ZERO,
        min_request_gap: Duration::from_millis(1),
        prearm: false,
        ..Default::default()
    }
}
fn ok_prepare() -> MockResponse {
    MockResponse::json(json!({"errno": 0, "data": {"token": "TOK", "ptoken": "PT=="}}))
}
fn code(c: i64) -> MockResponse {
    MockResponse::json(json!({"errno": c, "msg": "", "data": {}}))
}

fn run(s: &MockServer, o: BuyOptions) -> (BuyOutcome, Vec<BuyEvent>) {
    let c = BiliClient::new(Endpoints::all(s.url()));
    let clock = Clock(Instant::now());
    let mut b = Buyer::new(&c, tickets(), o, Box::new(|| 1_700_000_000_000), &clock).unwrap();
    let mut ev = vec![];
    let r = b.run(&mut |e| ev.push(e)).unwrap();
    (r, ev)
}
fn msgs(ev: &[BuyEvent]) -> Vec<String> {
    ev.iter().filter_map(|e| e.message.clone()).collect()
}

#[test]
fn success_after_retries_returns_payment_qr() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![
            code(100009),
            code(900001),
            MockResponse::json(json!({"errno": 0, "data": {"orderId": 777}})),
        ],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "weixin://pay/777"}}),
        )],
    );
    let (r, ev) = run(&s, opts());
    let BuyOutcome::Success {
        order_id,
        payment,
        payment_error,
    } = r
    else {
        panic!("{r:?}")
    };
    assert_eq!(order_id, json!(777));
    assert_eq!(
        payment.payment_code_url.as_deref(),
        Some("weixin://pay/777")
    );
    assert!(payment_error.is_none());
    let m = msgs(&ev);
    assert!(m.iter().any(|x| x == "[100009] 库存不足"));
    assert!(m.iter().any(|x| x == "[900001] 下单过快，被系统限制"));
    assert!(ev.iter().any(|e| e.kind == "payment_qr"));

    // request shapes the Python code relies on
    let prep = &s.requests_to(PREPARE)[0];
    assert_eq!(prep.query_param("project_id").as_deref(), Some("1002606"));
    assert_eq!(prep.header("cookie"), Some("SESSDATA=sess"));
    let pb: Value = serde_json::from_str(&prep.body).unwrap();
    assert_eq!(pb["buyer_info"], json!([{"id": 1, "name": "张三"}]));
    assert!(!pb["token"].as_str().unwrap().is_empty());
    let creates = s.requests_to(CREATE);
    assert_eq!(creates.len(), 3);
    assert_eq!(creates[0].query_param("ptoken").as_deref(), Some("PT"));
    let cb: Value = serde_json::from_str(&creates[0].body).unwrap();
    assert_eq!(cb["token"], "TOK");
    assert_eq!(cb["timestamp"], 1_700_000_000_000i64);
    assert_eq!(cb["buyer_info"], json!(r#"[{"id":1,"name":"张三"}]"#));
    for k in ["cookies", "detail", "username", "_prepare_buyer_info"] {
        assert!(cb.get(k).is_none(), "{k} leaked");
    }
    assert_eq!(
        cb["orderCreateUrl"],
        "https://show.bilibili.com/api/ticket/order/createV2"
    );
}

#[test]
fn token_expired_reprepares_then_succeeds_without_payment_code() {
    let s = MockServer::start();
    s.mock(
        "POST",
        PREPARE,
        vec![
            MockResponse::json(json!({"errno": 0, "data": {}})),
            ok_prepare(),
        ],
    );
    s.mock(
        "POST",
        CREATE,
        vec![
            code(100051),
            MockResponse::json(json!({"errno": 0, "data": {"orderId": "9"}})),
        ],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(json!({"errno": 100001}))],
    );
    let (r, ev) = run(
        &s,
        BuyOptions {
            max_rounds: Some(5),
            ..opts()
        },
    );
    let BuyOutcome::Success {
        payment,
        payment_error,
        ..
    } = r
    else {
        panic!("{r:?}")
    };
    assert!(payment_error.is_some() && payment.payment_code_url.is_none());
    let m = msgs(&ev);
    assert!(m
        .iter()
        .any(|x| x == "重新准备订单，原因：订单准备未返回有效 token"));
    assert!(m.iter().any(|x| x == "重新准备订单，原因：token过期"));
    assert_eq!(s.requests_to(PREPARE).len(), 3);
}

#[test]
fn unfinished_order_is_terminal_and_exposes_payment() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![MockResponse::json(
            json!({"errno": 100048, "data": {"orderId": 42}}),
        )],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "weixin://pay/42"}}),
        )],
    );
    let (r, _) = run(&s, opts());
    let BuyOutcome::Terminal {
        err,
        message,
        payment,
    } = r
    else {
        panic!("{r:?}")
    };
    assert_eq!(err, 100048);
    assert_eq!(message, "有尚未完成订单，停止重试");
    assert_eq!(
        payment.unwrap().payment_code_url.as_deref(),
        Some("weixin://pay/42")
    );
}

#[test]
fn duplicate_purchase_terminal_appends_server_message() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![MockResponse::json(
            json!({"errno": 100003, "msg": "已购买"}),
        )],
    );
    let (r, _) = run(&s, opts());
    assert_eq!(
        r,
        BuyOutcome::Terminal {
            err: 100003,
            message: "该项目每人限购1张，已存在购买订单，停止重试 | msg: 已购买".into(),
            payment: None
        }
    );
}

#[test]
fn rate_limit_412_and_price_change_are_retried() {
    let s = MockServer::start();
    s.mock(
        "POST",
        PREPARE,
        vec![MockResponse::status(429), ok_prepare()],
    );
    s.mock(
        "POST",
        CREATE,
        vec![
            MockResponse::status(429),
            MockResponse::text(412, "<html>"),
            MockResponse::json(json!({"errno": 100034, "data": {"pay_money": 12800}})),
            code(100009),
            MockResponse::json(json!({"errno": 0, "data": {"orderId": 1}})),
        ],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "u"}}),
        )],
    );
    let (r, ev) = run(&s, opts());
    assert!(matches!(r, BuyOutcome::Success { .. }), "{r:?}");
    let m = msgs(&ev);
    assert!(m
        .iter()
        .any(|x| x.starts_with("订单准备阶段请求被限流(HTTP 429)，退避")));
    assert!(m.iter().any(|x| x.starts_with("请求被限流(HTTP 429)")));
    assert!(m.iter().any(|x| x == "触发 412 风控"));
    assert!(m.iter().any(|x| x == "更新票价为：128"));
    // the batch after the price update carries the new pay_money
    let last: Value = serde_json::from_str(&s.requests_to(CREATE).last().unwrap().body).unwrap();
    assert_eq!(last["pay_money"], 12800);
}

#[test]
fn exhausting_retries_reprepares_until_rounds_run_out() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock("POST", CREATE, vec![code(100009)]);
    let (r, ev) = run(
        &s,
        BuyOptions {
            retry_limit: 2,
            max_rounds: Some(2),
            ..opts()
        },
    );
    assert_eq!(r, BuyOutcome::RoundsExhausted);
    assert_eq!(s.requests_to(CREATE).len(), 4);
    assert!(msgs(&ev)
        .iter()
        .any(|x| x.starts_with("本轮创建订单未成功，最后一次返回: [100009](库存不足)")));
}

#[test]
fn default_bbr_is_not_success_and_transport_errors_are_retried() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![MockResponse::json(json!({"errno": 0, "msg": "defaultBBR"}))],
    );
    let (r, _) = run(
        &s,
        BuyOptions {
            retry_limit: 1,
            max_rounds: Some(1),
            ..opts()
        },
    );
    assert_eq!(r, BuyOutcome::RoundsExhausted);

    let c = BiliClient::new(Endpoints::all("http://127.0.0.1:9"));
    let clock = Clock(Instant::now());
    let mut b = Buyer::new(
        &c,
        tickets(),
        BuyOptions {
            max_rounds: Some(1),
            ..opts()
        },
        Box::new(|| 0),
        &clock,
    )
    .unwrap();
    let mut ev = vec![];
    assert_eq!(
        b.run(&mut |e| ev.push(e)).unwrap(),
        BuyOutcome::RoundsExhausted
    );
    assert!(msgs(&ev).iter().any(|m| m.starts_with("订单准备请求异常")));
}

#[test]
fn page_gate_blocks_until_buy_button_then_buys() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/neul-next/ticket-renovation/detail.html",
        vec![
            MockResponse::text(200, "<div id=app></div>"),
            MockResponse::text(200, "<a>立即购票</a>"),
        ],
    );
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(json!({"data": {"canClick": false}}))],
    );
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"orderId": 5}}),
        )],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "u"}}),
        )],
    );
    let gate = PageGateOptions {
        page_url: String::new(),
        timeout_seconds: 5.0,
        check_before_seconds: 0.0,
        poll_interval_seconds: 0.1,
    };
    let (r, ev) = run(
        &s,
        BuyOptions {
            page_gate: Some(gate),
            ..opts()
        },
    );
    assert!(matches!(r, BuyOutcome::Success { .. }));
    assert!(msgs(&ev)
        .iter()
        .any(|m| m == "购票页校验：检测到「立即购票」，允许开始抢票。"));
    assert_eq!(
        s.requests_to("/neul-next/ticket-renovation/detail.html")[0]
            .query_param("id")
            .as_deref(),
        Some("1002606")
    );
}

#[test]
fn page_gate_timeout_stops_before_prepare() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/neul-next/ticket-renovation/detail.html",
        vec![MockResponse::text(200, "nothing")],
    );
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(json!({"data": {"canClick": false}}))],
    );
    let gate = PageGateOptions {
        page_url: String::new(),
        timeout_seconds: 1.0,
        check_before_seconds: 0.0,
        poll_interval_seconds: 0.1,
    };
    let (r, ev) = run(
        &s,
        BuyOptions {
            page_gate: Some(gate),
            ..opts()
        },
    );
    assert_eq!(r, BuyOutcome::PageGateTimeout);
    assert!(ev.iter().any(|e| e.kind == "error"));
    assert!(s.requests_to(PREPARE).is_empty());
}

#[test]
fn stop_flag_and_bad_tickets() {
    let s = MockServer::start();
    let c = BiliClient::new(Endpoints::all(s.url()));
    let clock = Clock(Instant::now());
    let mut b = Buyer::new(&c, tickets(), opts(), Box::new(|| 0), &clock).unwrap();
    b.running.store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(b.run(&mut |_| {}).unwrap(), BuyOutcome::Stopped);
    assert!(Buyer::new(&c, json!([]), opts(), Box::new(|| 0), &clock).is_err());
    assert!(Buyer::new(
        &c,
        json!({"cookies": "bad"}),
        opts(),
        Box::new(|| 0),
        &clock
    )
    .is_err());
}
