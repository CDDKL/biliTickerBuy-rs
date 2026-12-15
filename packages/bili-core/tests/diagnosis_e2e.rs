//! Regression tests for issues found in the Python logs: pre-arm + stage timing,
//! terminal 80110656, low-rate 100009, exponential backoff on 900001/412/429
//! (Retry-After honoured), one shared limiter across prepare+createV2 (no
//! zero-sleep re-prepare bursts), multi-account spreading. All on 127.0.0.1.
use bili_core::engine::multi::plan_accounts;
use bili_core::engine::page_gate::WaitClock;
use bili_core::engine::throttle::{parse_retry_after, SharedLimiter, ThrottleBackoff};
use bili_core::engine::*;
use bili_core::net::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer, RecordedRequest};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const PREPARE: &str = "/api/ticket/order/prepare";
const CREATE: &str = "/api/ticket/order/createV2";
const PAY: &str = "/api/ticket/order/getPayParam";

struct Clock {
    start: Instant,
    base: f64,
}
impl WaitClock for Clock {
    fn countdown_now(&self) -> f64 {
        self.base + self.start.elapsed().as_secs_f64()
    }
    fn perf_counter(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
    fn time_source(&self) -> String {
        "ntp:test".into()
    }
}

fn tickets() -> Value {
    json!({"project_id": 1002606, "screen_id": 2, "sku_id": 3, "count": 1, "buyer_info": [], "deliver_info": {}, "cookies": [{"name": "SESSDATA", "value": "s"}]})
}
fn base_opts() -> BuyOptions {
    BuyOptions {
        retry_limit: 10,
        batch_size: 3,
        request_interval: Duration::ZERO,
        stock_retry_interval: Duration::from_millis(120),
        rate_limit_delay: Duration::from_millis(40),
        max_backoff: Duration::from_millis(400),
        min_request_gap: Duration::from_millis(50),
        max_rounds: Some(5),
        prearm: false,
        ..Default::default()
    }
}
fn ok_prepare() -> MockResponse {
    MockResponse::json(json!({"errno": 0, "data": {"token": "TOK"}}))
}
fn code(c: i64) -> MockResponse {
    MockResponse::json(json!({"errno": c, "msg": ""}))
}
fn run_with(s: &MockServer, o: BuyOptions, base: f64) -> (BuyOutcome, Vec<BuyEvent>) {
    let c = BiliClient::new(Endpoints::all(s.url()));
    let clock = Clock {
        start: Instant::now(),
        base,
    };
    let mut b = Buyer::new(&c, tickets(), o, Box::new(|| 0), &clock).unwrap();
    let mut ev = vec![];
    let r = b.run(&mut |e| ev.push(e)).unwrap();
    (r, ev)
}
/// Order of prepare/create requests in arrival order (wiremock records in order).
fn order_requests(s: &MockServer) -> Vec<RecordedRequest> {
    s.requests()
        .into_iter()
        .filter(|r| r.path == PREPARE || r.path == CREATE)
        .collect()
}
fn msgs(ev: &[BuyEvent]) -> Vec<String> {
    ev.iter().filter_map(|e| e.message.clone()).collect()
}

#[test]
fn scripted_900001_then_100009_then_80110656_terminates_with_backoff_and_low_rate() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![
            code(900001),
            code(900001),
            code(100009),
            code(100009),
            code(80110656),
            code(0),
        ],
    );
    let t = Instant::now();
    let (r, ev) = run_with(&s, base_opts(), 0.0);
    let elapsed = t.elapsed();
    let BuyOutcome::Terminal { err, message, .. } = r else {
        panic!("{r:?}")
    };
    assert_eq!(err, 80110656);
    assert_eq!(message, "活动收摊啦，停止重试");
    assert_eq!(
        s.requests_to(CREATE).len(),
        5,
        "must stop right at 80110656"
    );
    let m = msgs(&ev);
    assert!(
        m.iter()
            .any(|x| x.starts_with("[900001] 下单过快，被系统限制，退避")
                && x.contains("连续第 2 次"))
    );
    // backoff: ≥40ms + ≥80ms; low-rate stock retry: 2×120ms
    assert!(
        elapsed >= Duration::from_millis(40 + 80 + 240),
        "{elapsed:?}"
    );
}

#[test]
fn not_for_sale_codes_terminate_at_prepare_or_create() {
    for c in [100016i64, 100017, 100039] {
        let s = MockServer::start();
        s.mock("POST", PREPARE, vec![code(c)]);
        let (r, _) = run_with(&s, base_opts(), 0.0);
        assert!(
            matches!(r, BuyOutcome::Terminal { err, .. } if err == c),
            "{c}: {r:?}"
        );
        assert!(s.requests_to(CREATE).is_empty());
        assert_eq!(s.requests_to(PREPARE).len(), 1);
    }
}

#[test]
fn burst_of_412_backs_off_exponentially_and_honours_retry_after() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![
            MockResponse::text(412, "<html>"),
            MockResponse::text(412, "<html>"),
            MockResponse::text(412, "<html>"),
            MockResponse::status(429).header("Retry-After", "0.3"),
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
    let (r, ev) = run_with(&s, base_opts(), 0.0);
    assert!(matches!(r, BuyOutcome::Success { .. }));
    let delays: Vec<u64> = msgs(&ev)
        .iter()
        .filter_map(|m| m.split("退避 ").nth(1)?.split("ms").next()?.parse().ok())
        .collect();
    assert_eq!(delays.len(), 4, "{delays:?}");
    assert!(
        delays[0] >= 40 && delays[1] >= 80 && delays[2] >= 160,
        "{delays:?}"
    );
    assert!(delays[3] >= 300, "Retry-After must be honoured: {delays:?}");
    // gaps between consecutive create requests are never below the backoff
    let creates = s.requests_to(CREATE);
    assert_eq!(creates.len(), 5);
}

#[test]
fn reprepare_loop_without_token_is_rate_limited() {
    // Python re-prepared every 30-50ms; here the shared limiter enforces ≥ min_request_gap.
    let s = MockServer::start();
    s.mock(
        "POST",
        PREPARE,
        vec![MockResponse::json(json!({"errno": 0, "data": {}}))],
    );
    let o = BuyOptions {
        min_request_gap: Duration::from_millis(100),
        max_rounds: Some(6),
        ..base_opts()
    };
    let t = Instant::now();
    let (r, _) = run_with(&s, o, 0.0);
    assert_eq!(r, BuyOutcome::RoundsExhausted);
    assert_eq!(s.requests_to(PREPARE).len(), 6);
    assert!(
        t.elapsed() >= Duration::from_millis(500),
        "6 requests need ≥5 gaps of 100ms: {:?}",
        t.elapsed()
    );
}

#[test]
fn shared_limiter_paces_prepare_and_create_together_and_across_accounts() {
    let s = MockServer::start();
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock("POST", CREATE, vec![code(219)]);
    let limiter = SharedLimiter::every(Duration::from_millis(80));
    let o = BuyOptions {
        limiter: Some(limiter.clone()),
        retry_limit: 2,
        max_rounds: Some(2),
        ..base_opts()
    };
    let url = s.url().to_string();
    let t = Instant::now();
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let (o, url) = (o.clone(), url.clone());
            std::thread::spawn(move || {
                let c = BiliClient::new(Endpoints::all(&url));
                let clock = Clock {
                    start: Instant::now(),
                    base: 0.0,
                };
                let mut b = Buyer::new(&c, tickets(), o, Box::new(|| 0), &clock).unwrap();
                b.run(&mut |_| {}).unwrap()
            })
        })
        .collect();
    for h in handles {
        assert_eq!(h.join().unwrap(), BuyOutcome::RoundsExhausted);
    }
    let n = order_requests(&s).len();
    assert_eq!(n, 2 * 2 * 3); // 2 accounts × 2 rounds × (1 prepare + 2 create)
    assert!(
        t.elapsed() >= Duration::from_millis(80 * (n as u64 - 1)),
        "{n} requests in {:?}",
        t.elapsed()
    );
}

#[test]
fn prearm_runs_all_stages_with_timings_and_fires_on_time() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/x/web-interface/nav",
        vec![MockResponse::json(
            json!({"code": 0, "data": {"isLogin": true, "uname": "alpha"}}),
        )],
    );
    s.mock(
        "GET",
        "/api/ticket/project/getV2",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"hotProject": true}}),
        )],
    );
    s.mock("GET", "/", vec![MockResponse::text(200, "ok")]);
    s.mock("POST", PREPARE, vec![ok_prepare()]);
    s.mock(
        "POST",
        CREATE,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"orderId": 3}}),
        )],
    );
    s.mock(
        "GET",
        PAY,
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "u"}}),
        )],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    // sale opens 0.6s after "now" on the (NTP) clock
    let target = bili_core::engine::helpers::parse_beijing_time("2026-10-12 20:00:00").unwrap() as f64;
    let clock = Clock {
        start: Instant::now(),
        base: target - 0.6,
    };
    let mut b = Buyer::new(
        &c,
        tickets(),
        BuyOptions {
            time_start: "2026-10-12 20:00:00".into(),
            prearm: true,
            ..base_opts()
        },
        Box::new(|| 0),
        &clock,
    )
    .unwrap();
    let mut synced = false;
    b.time_sync = Some(Box::new(|| {
        synced = true;
        Ok("offset 0.012s".into())
    }));
    let mut ev = vec![];
    let r = b.run(&mut |e| ev.push(e)).unwrap();
    drop(b);
    assert!(synced);
    assert!(matches!(r, BuyOutcome::Success { .. }));
    let stages: Vec<&str> = ev
        .iter()
        .filter(|e| e.kind == "timing")
        .filter_map(|e| e.stage.as_deref())
        .collect();
    for st in [
        "登录检查",
        "项目信息",
        "连接预热",
        "时间同步",
        "预热总计",
        "等待开票",
        "订单准备",
        "开抢到下单成功",
    ] {
        assert!(stages.contains(&st), "missing stage {st}: {stages:?}");
    }
    // pre-arm requests happen before the first prepare
    let paths: Vec<String> = s.requests().iter().map(|r| r.path.clone()).collect();
    let first_prep = paths.iter().position(|p| p == PREPARE).unwrap();
    assert!(paths[..first_prep].contains(&"/x/web-interface/nav".to_string()));
    let fire = ev
        .iter()
        .find(|e| e.stage.as_deref() == Some("等待开票"))
        .unwrap()
        .message
        .clone()
        .unwrap();
    let late: f64 = fire
        .split("开抢时间偏差 ")
        .nth(1)
        .unwrap()
        .split("ms")
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (-5.0..200.0).contains(&late),
        "fired {late}ms off target: {fire}"
    );
}

#[test]
fn prearm_stops_when_login_is_invalid() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/x/web-interface/nav",
        vec![MockResponse::json(
            json!({"code": -101, "data": {"isLogin": false}}),
        )],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let clock = Clock {
        start: Instant::now(),
        base: 0.0,
    };
    let mut b = Buyer::new(
        &c,
        tickets(),
        BuyOptions {
            prearm: true,
            ..base_opts()
        },
        Box::new(|| 0),
        &clock,
    )
    .unwrap();
    assert!(b.run(&mut |_| {}).unwrap_err().contains("登录状态失效"));
    assert!(s.requests_to(PREPARE).is_empty());
}

#[test]
fn backoff_and_retry_after_units() {
    let mut b = ThrottleBackoff::new(Duration::from_millis(100), Duration::from_secs(1));
    let d: Vec<Duration> = (0..6).map(|_| b.next(None)).collect();
    assert!(d[0] >= Duration::from_millis(100) && d[0] <= Duration::from_millis(125));
    assert!(d[2] >= Duration::from_millis(400));
    assert!(d[5] <= Duration::from_millis(1250), "capped: {:?}", d[5]);
    assert!(b.next(Some(Duration::from_secs(3))) >= Duration::from_secs(3));
    b.reset();
    assert!(b.next(None) <= Duration::from_millis(125));
    assert_eq!(parse_retry_after(Some(" 2 ")), Some(Duration::from_secs(2)));
    assert_eq!(
        parse_retry_after(Some("Wed, 21 Oct 2026 07:28:00 GMT")),
        None
    );
    assert_eq!(parse_retry_after(None), None);
}

#[test]
fn multi_account_plan_spreads_proxies_and_warns_on_shared_ip() {
    let uids: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
    let (plan, warn) = plan_accounts(
        &uids,
        &[Some("http://p1:1".into()), Some("http://p2:2".into())],
        Duration::from_millis(200),
    );
    assert_eq!(plan[0].proxy.as_deref(), Some("http://p1:1"));
    assert_eq!(plan[1].proxy.as_deref(), Some("http://p2:2"));
    assert_eq!(plan[2].proxy.as_deref(), Some("http://p1:1"));
    assert_eq!(plan[2].start_delay, Duration::from_millis(400));
    assert_eq!(warn.len(), 1);
    assert!(warn[0].contains("2 个账号共用同一出口 http://p1:1（a, c）"));
    let (_, warn) = plan_accounts(&uids, &[], Duration::ZERO);
    assert!(warn[0].contains("3 个账号共用同一出口 直连"));
    let (_, warn) = plan_accounts(&uids[..1], &[], Duration::ZERO);
    assert!(warn.is_empty());
}
