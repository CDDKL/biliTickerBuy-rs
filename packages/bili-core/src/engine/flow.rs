//! The buy loop (port of `task/buy.py::buy_stream`, with fixes from log diagnosis):
//! pre-arm (login, project, connection warm-up, time sync) → wait on the
//! NTP-corrected clock → prepare → createV2 (retry / re-prepare / terminal) →
//! payment info. Every prepare and createV2 request passes one shared token-bucket
//! limiter, and throttling responses (900001/412/429) back off exponentially.
use crate::engine::buy_refresh_count::{RefreshCountScheduler, DEFAULT_REFRESH_INTERVAL_MAX_COUNT, DEFAULT_REFRESH_INTERVAL_MIN_COUNT};
use crate::engine::ctoken::{
    generate_browser_window_state, init_ctoken_state, sim_ctoken_state, BrowserWindowState,
};
use crate::engine::helpers::*;
use crate::engine::page_gate::{
    check_ticket_page_availability, mobile_ticket_page_url, wait_until_start, WaitClock,
    WaitOptions,
};
use crate::engine::payment::{build_payment_result_with_fallback, PaymentResult};
use crate::engine::throttle::{parse_retry_after, SharedLimiter, ThrottleBackoff};
use crate::auth::{cookies_header, Cookie};
use crate::net::{errno, BiliClient, ErrorCodes, HttpError, Response};
use serde::Serialize;
use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const DEFAULT_CREATE_RETRY_LIMIT: usize = 20;
pub const DEFAULT_CREATE_REQUEST_BATCH_SIZE: usize = 3;

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct BuyEvent {
    pub kind: &'static str,
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_current: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attempt_total: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub countdown: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub payment: Option<PaymentResult>,
    /// Stage name + duration for `kind == "timing"`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elapsed_ms: Option<u128>,
}

fn ev(kind: &'static str, m: impl Into<String>) -> BuyEvent {
    BuyEvent {
        kind,
        message: Some(m.into()),
        ..Default::default()
    }
}
fn timing(stage: &str, d: Duration, extra: &str) -> BuyEvent {
    BuyEvent {
        kind: "timing",
        message: Some(format!("阶段「{stage}」耗时 {}ms{extra}", d.as_millis())),
        stage: Some(stage.into()),
        elapsed_ms: Some(d.as_millis()),
        ..Default::default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum BuyOutcome {
    Success {
        order_id: Value,
        payment: PaymentResult,
        payment_error: Option<String>,
    },
    Terminal {
        err: i64,
        message: String,
        payment: Option<PaymentResult>,
    },
    PageGateTimeout,
    Stopped,
    /// `max_rounds` prepare rounds finished without success.
    RoundsExhausted,
}

#[derive(Debug, Clone)]
pub struct PageGateOptions {
    pub page_url: String,
    pub timeout_seconds: f64,
    pub check_before_seconds: f64,
    pub poll_interval_seconds: f64,
}

#[derive(Clone)]
pub struct BuyOptions {
    pub time_start: String,
    pub retry_limit: usize,
    pub batch_size: usize,
    /// Extra pause after an ordinary failed createV2 attempt.
    pub request_interval: Duration,
    /// Pause after 100009 (库存不足): keep polling, but at a low rate.
    pub stock_retry_interval: Duration,
    /// Base / cap for exponential backoff on 900001 / 412 / 429.
    pub rate_limit_delay: Duration,
    pub max_backoff: Duration,
    /// Minimum gap between any two prepare/createV2 requests (token bucket).
    pub min_request_gap: Duration,
    /// Share one limiter across several buyers (multi-account on one IP).
    pub limiter: Option<Arc<SharedLimiter>>,
    pub max_rounds: Option<usize>,
    pub page_gate: Option<PageGateOptions>,
    /// Run pre-arm checks (login, project, warm-up) before waiting.
    pub prearm: bool,
    /// Minimum number of create attempts between periodic project re-checks.
    pub refresh_interval_min_count: i64,
    /// Maximum number of create attempts between periodic project re-checks.
    pub refresh_interval_max_count: i64,
    /// Internal create-order request transport strategy (`standard` or `local_fanout`).
    pub create_request_proxy_strategy: String,
    /// H2 connection count per source IP for local fan-out create requests.
    pub h2_connections_per_source_ip: usize,
}
impl Default for BuyOptions {
    fn default() -> Self {
        Self {
            time_start: String::new(),
            retry_limit: DEFAULT_CREATE_RETRY_LIMIT,
            batch_size: DEFAULT_CREATE_REQUEST_BATCH_SIZE,
            request_interval: Duration::from_millis(1000),
            stock_retry_interval: Duration::from_millis(1500),
            rate_limit_delay: Duration::from_millis(300),
            max_backoff: Duration::from_secs(10),
            min_request_gap: Duration::from_millis(1000),
            limiter: None,
            max_rounds: None,
            page_gate: None,
            prearm: true,
            refresh_interval_min_count: DEFAULT_REFRESH_INTERVAL_MIN_COUNT,
            refresh_interval_max_count: DEFAULT_REFRESH_INTERVAL_MAX_COUNT,
            create_request_proxy_strategy: "standard".to_string(),
            h2_connections_per_source_ip: crate::net::H2CLIENT_CONNECTIONS_PER_SOURCE_IP,
        }
    }
}

/// Default wait clock backed by the calibrated [`crate::net::TimeUtil`].
pub struct TimeUtilClock<'a> {
    pub time: &'a crate::net::TimeUtil,
    start: Instant,
}
impl<'a> TimeUtilClock<'a> {
    pub fn new(time: &'a crate::net::TimeUtil) -> Self {
        Self {
            time,
            start: Instant::now(),
        }
    }
}
impl WaitClock for TimeUtilClock<'_> {
    fn countdown_now(&self) -> f64 {
        self.time.countdown_now()
    }
    fn perf_counter(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
    fn time_source(&self) -> String {
        self.time.countdown_time_source().to_string()
    }
    fn timeoffset(&self) -> f64 {
        self.time.timeoffset
    }
}

pub type TimeSync<'a> = Box<dyn FnMut() -> Result<String, String> + 'a>;

pub struct Buyer<'a> {
    pub client: &'a BiliClient,
    pub opts: BuyOptions,
    pub running: Arc<AtomicBool>,
    /// Calibrated reference time in ms.
    pub now_ms: Box<dyn Fn() -> i64 + 'a>,
    pub wait_clock: &'a dyn WaitClock,
    /// Optional NTP sync run during pre-arm; returns a summary for the log.
    pub time_sync: Option<TimeSync<'a>>,
    pub limiter: Arc<SharedLimiter>,
    tickets: Map<String, Value>,
    window: BrowserWindowState,
    backoff: ThrottleBackoff,
}

enum Sent {
    Json(Value),
    NonJson(Response),
    Throttled(Option<Duration>, String),
    Failed(String),
}

impl<'a> Buyer<'a> {
    /// `tickets_info` is the config JSON produced by the 配置 tab (incl. `cookies`).
    pub fn new(
        client: &'a BiliClient,
        tickets_info: Value,
        opts: BuyOptions,
        now_ms: Box<dyn Fn() -> i64 + 'a>,
        wait_clock: &'a dyn WaitClock,
    ) -> Result<Self, String> {
        let Value::Object(mut t) = tickets_info else {
            return Err("tickets_info 必须是 JSON 对象".into());
        };
        let cookies: Vec<Cookie> = serde_json::from_value(t.remove("cookies").unwrap_or(json!([])))
            .map_err(|e| format!("cookies 格式错误: {e}"))?;
        client.set_cookie_header(cookies_header(&cookies));
        let buyer = t.get("buyer_info").cloned().unwrap_or(json!([]));
        t.insert("_prepare_buyer_info".into(), buyer.clone());
        t.insert("buyer_info".into(), json!(buyer.to_string()));
        let deliver = t.get("deliver_info").cloned().unwrap_or(json!({}));
        t.insert("deliver_info".into(), json!(deliver.to_string()));
        let limiter = opts
            .limiter
            .clone()
            .unwrap_or_else(|| SharedLimiter::every(opts.min_request_gap));
        let backoff = ThrottleBackoff::new(opts.rate_limit_delay, opts.max_backoff);
        Ok(Self {
            client,
            opts,
            running: Arc::new(AtomicBool::new(true)),
            now_ms,
            wait_clock,
            time_sync: None,
            limiter,
            tickets: t,
            window: generate_browser_window_state(),
            backoff,
        })
    }

    pub fn tickets(&self) -> &Map<String, Value> {
        &self.tickets
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Rate-limited POST, classified.
    fn send(&self, url: &str, body: &Value) -> Sent {
        self.limiter.wait();
        match self.client.post_json(url, body) {
            Ok(r) if r.status == 412 => Sent::Throttled(
                parse_retry_after(r.header("retry-after")),
                "触发 412 风控".into(),
            ),
            Ok(r) => match r.json() {
                Ok(v) => Sent::Json(v),
                Err(_) => Sent::NonJson(r),
            },
            Err(HttpError::RateLimited(r)) => Sent::Throttled(
                parse_retry_after(r.header("retry-after")),
                "请求被限流(HTTP 429)".into(),
            ),
            Err(e) => Sent::Failed(e.to_string()),
        }
    }

    fn throttle_sleep(
        &mut self,
        retry_after: Option<Duration>,
        what: &str,
        out: &mut dyn FnMut(BuyEvent),
    ) {
        let d = self.backoff.next(retry_after);
        out(ev(
            "status",
            format!(
                "{what}，退避 {}ms 后继续（连续第 {} 次）",
                d.as_millis(),
                self.backoff.streak
            ),
        ));
        std::thread::sleep(d);
    }

    /// Pre-arm everything that can be done before the sale opens and log stage durations.
    pub fn prearm(&mut self, out: &mut dyn FnMut(BuyEvent)) -> Result<(), String> {
        let show = self.client.endpoints.show.clone();
        let api = self.client.endpoints.api.clone();
        let pid = self
            .tickets
            .get("project_id")
            .map(value_to_plain)
            .unwrap_or_default();
        let t = Instant::now();
        let nav = self
            .client
            .get_json(&format!("{api}/x/web-interface/nav"))
            .map_err(|e| format!("登录状态检查失败: {e}"))?;
        if nav.pointer("/data/isLogin") != Some(&json!(true)) {
            out(ev("error", "登录状态失效，请重新登录"));
            return Err("登录状态失效，请重新登录".into());
        }
        out(timing(
            "登录检查",
            t.elapsed(),
            &format!(
                "（{}）",
                nav.pointer("/data/uname")
                    .and_then(Value::as_str)
                    .unwrap_or("")
            ),
        ));
        let t = Instant::now();
        match self.client.get_json(&format!(
            "{show}/api/ticket/project/getV2?version=134&id={pid}&project_id={pid}"
        )) {
            Ok(v) if errno(&v) == Some(0) => {
                if v.pointer("/data/hotProject") == Some(&json!(true)) {
                    self.tickets.insert("is_hot_project".into(), json!(true));
                }
                out(timing("项目信息", t.elapsed(), ""));
            }
            Ok(v) => out(timing(
                "项目信息",
                t.elapsed(),
                &format!("（失败，忽略：{}）", format_status_result("项目详情", &v)),
            )),
            Err(e) => out(timing(
                "项目信息",
                t.elapsed(),
                &format!("（失败，忽略：{e}）"),
            )),
        }
        let t = Instant::now();
        let warm = self.client.get(&format!("{show}/")).map(|r| r.status);
        out(timing(
            "连接预热",
            t.elapsed(),
            &match warm {
                Ok(s) => format!("（HTTP {s}）"),
                Err(e) => format!("（失败，忽略：{e}）"),
            },
        ));
        if let Some(sync) = self.time_sync.as_mut() {
            let t = Instant::now();
            let r = sync();
            out(timing(
                "时间同步",
                t.elapsed(),
                &match r {
                    Ok(s) => format!("（{s}）"),
                    Err(e) => format!("（失败，使用本地时间：{e}）"),
                },
            ));
        }
        Ok(())
    }

    /// Fetches project detail again and prewarms the H2 connection (pure pull,
    /// called from the periodic counter and the `100001` maintenance path).
    fn refresh_hot_and_warm(&mut self, out: &mut dyn FnMut(BuyEvent)) -> Result<(), String> {
        let show = self.client.endpoints.show.clone();
        let pid = self
            .tickets
            .get("project_id")
            .map(value_to_plain)
            .unwrap_or_default();
        out(ev("status", "预热/复检：开始拉取项目详情并预热连接"));
        let v = self
            .client
            .get_json(&format!(
                "{show}/api/ticket/project/getV2?version=134&id={pid}&project_id={pid}"
            ))
            .map_err(|e| format!("循环内项目详情复检失败: {e}"))?;
        if v.pointer("/data/hotProject") == Some(&json!(true))
            && self.tickets.get("is_hot_project") != Some(&json!(true))
        {
            self.tickets.insert("is_hot_project".into(), json!(true));
            out(ev("status", "预热/复检：检测到 hotProject=True，已升级为 hot 抢票策略"));
        } else {
            out(ev("status", "预热/复检完成。"));
        }
        self.client.prewarm_h2_connection(&format!("{show}/"));
        Ok(())
    }

    pub fn run(&mut self, out: &mut dyn FnMut(BuyEvent)) -> Result<BuyOutcome, String> {
        let run_start = Instant::now();
        if self.opts.prearm {
            self.prearm(out)?;
        }
        out(timing("预热总计", run_start.elapsed(), ""));

        // ---- wait / page gate ----
        let pid = self
            .tickets
            .get("project_id")
            .map(value_to_plain)
            .unwrap_or_default();
        let gate = self.opts.page_gate.clone();
        let cookie = self.client.cookie_header();
        let client = self.client;
        let mut check = gate.as_ref().map(|g| {
            let url = if g.page_url.trim().is_empty() {
                mobile_ticket_page_url(&client.endpoints.mall, &pid).unwrap_or_default()
            } else {
                g.page_url.clone()
            };
            move || {
                let r = check_ticket_page_availability(client, &cookie, &url);
                Ok((r.ready, r.message()))
            }
        });
        let wopts = gate
            .as_ref()
            .map(|g| WaitOptions {
                page_check_before_seconds: g.check_before_seconds,
                page_timeout_seconds: g.timeout_seconds,
                page_poll_interval_seconds: g.poll_interval_seconds,
            })
            .unwrap_or_default();
        let wait_start = Instant::now();
        let ok = wait_until_start(
            self.wait_clock,
            &self.opts.time_start,
            None,
            check
                .as_mut()
                .map(|c| c as &mut dyn FnMut() -> Result<(bool, String), String>),
            &wopts,
            &mut |w| {
                if w.message.is_some() || w.countdown.is_some() {
                    out(BuyEvent {
                        kind: if w.page_gate_timeout {
                            "error"
                        } else {
                            "status"
                        },
                        message: w.message,
                        countdown: w.countdown,
                        status: w.page_gate_timeout.then_some("failed"),
                        ..Default::default()
                    })
                }
            },
        )?;
        let lateness = parse_beijing_time(&self.opts.time_start)
            .map(|t| (self.wait_clock.countdown_now() - t as f64) * 1000.0);
        out(timing(
            "等待开票",
            wait_start.elapsed(),
            &lateness
                .map(|l| {
                    format!(
                        "，开抢时间偏差 {l:+.0}ms（时间源 {}）",
                        self.wait_clock.time_source()
                    )
                })
                .unwrap_or_default(),
        ));
        if !ok {
            return Ok(BuyOutcome::PageGateTimeout);
        }

        let show = self.client.endpoints.show.clone();
        let mall = self.client.endpoints.mall.clone();
        let retry_limit = self.opts.retry_limit.max(1);
        let mut token_payload = build_token_payload(&self.tickets);
        let mut refresh_scheduler = RefreshCountScheduler::new(
            self.opts.refresh_interval_min_count,
            self.opts.refresh_interval_max_count,
        );
        let mut rounds = 0usize;
        while self.is_running() {
            if let Some(m) = self.opts.max_rounds {
                if rounds >= m {
                    return Ok(BuyOutcome::RoundsExhausted);
                }
            }
            rounds += 1;
            // ---- prepare ----
            let prep_start = Instant::now();
            let t0 = (self.now_ms)();
            let href = format!("{mall}/neul-next/ticket-renovation/detail.html?id={pid}");
            let state = init_ctoken_state(
                self.window,
                fastrand::i64(2..=10),
                crate::net::DESKTOP_UA.len() as i64,
                href.len() as i64,
                4.0,
                t0,
                t0,
            );
            out(ev("stage", "开始准备订单"));
            token_payload["token"] = json!(state.snapshot(t0).generate_prepare_ctoken());
            let prep = match self.send(
                &format!("{show}/api/ticket/order/prepare?project_id={pid}"),
                &token_payload,
            ) {
                Sent::Json(v) => {
                    self.backoff.reset();
                    v
                }
                Sent::Throttled(ra, why) => {
                    self.throttle_sleep(ra, &format!("订单准备阶段{why}"), out);
                    continue;
                }
                Sent::NonJson(r) => {
                    out(ev(
                        "status",
                        summarize_non_json_response(
                            "订单准备接口",
                            r.status,
                            r.header("content-type"),
                        ),
                    ));
                    continue;
                }
                Sent::Failed(e) => {
                    out(ev("status", format!("订单准备请求异常: {e}")));
                    continue;
                }
            };
            out(ev("status", format_status_result("订单准备结果", &prep)));
            out(timing("订单准备", prep_start.elapsed(), ""));
            let perr = errno(&prep).unwrap_or(-1);
            if let Some(rule) = create_order_terminal_rule(perr).filter(|r| !r.expose_payment_url) {
                let message = ErrorCodes::append_response_message(perr, rule.message, Some(&prep));
                out(BuyEvent {
                    kind: "status",
                    message: Some(message.clone()),
                    status: Some(rule.status),
                    ..Default::default()
                });
                return Ok(BuyOutcome::Terminal {
                    err: perr,
                    message,
                    payment: None,
                });
            }
            if is_throttle_code(perr) {
                self.throttle_sleep(None, &ErrorCodes::format_attempt_result(perr, &prep), out);
                continue;
            }
            let Some(order_token) = extract_prepare_token(Some(&prep)) else {
                out(ev(
                    "status",
                    format_reprepare_reason("订单准备未返回有效 token"),
                ));
                continue;
            };

            // ---- createV2 attempts ----
            let mut outcome = RetryOutcome::default();
            let mut attempt = 1usize;
            let mut reprepare = false;
            while attempt <= retry_limit && !reprepare {
                let batch_end = (attempt + self.opts.batch_size.max(1) - 1).min(retry_limit);
                let now = (self.now_ms)();
                let ctoken = sim_ctoken_state(&state, now).generate_create_ctoken();
                let (url, payload) = prepare_create_request(
                    &show,
                    &self.tickets,
                    &order_token,
                    now,
                    &ctoken,
                    Some(&prep),
                );
                let mut price_changed = false;
                while attempt <= batch_end && !price_changed {
                    if !self.is_running() {
                        out(ev("status", "抢票结束"));
                        return Ok(BuyOutcome::Stopped);
                    }
                    let at = |m: String| BuyEvent {
                        kind: "attempt",
                        message: Some(m),
                        attempt_current: Some(attempt),
                        attempt_total: Some(retry_limit),
                        ..Default::default()
                    };
                    let mut pause = Duration::ZERO;
                    match self.send(&url, &payload) {
                        Sent::Json(ret) => {
                            let err = errno(&ret).unwrap_or(-1);
                            outcome.set_response(err, ret.clone());
                            self.client.handle_100001(err);
                            if err == 100001 {
                                if let Err(e) = self.refresh_hot_and_warm(out) {
                                    out(ev("status", format!("循环内项目详情复检失败（忽略）：{e}")));
                                }
                                refresh_scheduler.on_100001();
                            }
                            if is_create_success(&ret, err) {
                                out(BuyEvent {
                                    kind: "success",
                                    message: Some("创建订单成功".into()),
                                    attempt_current: Some(attempt),
                                    attempt_total: Some(retry_limit),
                                    ..Default::default()
                                });
                                let order_id = extract_order_id(Some(&ret)).unwrap_or(Value::Null);
                                let (payment, payment_error) =
                                    build_payment_result_with_fallback(self.client, &order_id);
                                if let Some(e) = &payment_error {
                                    out(ev("status", format!("订单已创建，但未获取到支付二维码；该订单可能无需付款，将继续返回订单详情页: {e}")));
                                }
                                out(BuyEvent {
                                    kind: "payment_qr",
                                    message: payment
                                        .payment_code_url
                                        .clone()
                                        .map(|u| format!("PAYMENT_CODE_URL={u}")),
                                    status: Some("succeeded"),
                                    payment: Some(payment.clone()),
                                    ..Default::default()
                                });
                                out(timing("开抢到下单成功", run_start.elapsed(), ""));
                                return Ok(BuyOutcome::Success {
                                    order_id,
                                    payment,
                                    payment_error,
                                });
                            }
                            out(at(ErrorCodes::format_attempt_result(err, &ret)));
                            if let Some(rule) = create_order_terminal_rule(err) {
                                let message = ErrorCodes::append_response_message(
                                    err,
                                    rule.message,
                                    Some(&ret),
                                );
                                let payment = rule
                                    .expose_payment_url
                                    .then(|| extract_order_id(Some(&ret)))
                                    .flatten()
                                    .map(|id| {
                                        build_payment_result_with_fallback(self.client, &id).0
                                    });
                                out(BuyEvent {
                                    kind: "status",
                                    message: Some(message.clone()),
                                    status: Some(rule.status),
                                    payment: payment.clone(),
                                    ..Default::default()
                                });
                                return Ok(BuyOutcome::Terminal {
                                    err,
                                    message,
                                    payment,
                                });
                            }
                            if is_throttle_code(err) {
                                self.throttle_sleep(
                                    None,
                                    &ErrorCodes::format_attempt_result(err, &ret),
                                    out,
                                );
                            } else {
                                self.backoff.reset();
                                match err {
                                    100051 => {
                                        out(ev("status", format_reprepare_reason("token过期")));
                                        reprepare = true;
                                    }
                                    100009 => pause = self.opts.stock_retry_interval,
                                    100034 => {
                                        if let Some(pm) = ret.pointer("/data/pay_money").cloned() {
                                            out(ev(
                                                "status",
                                                format!(
                                                    "更新票价为：{}",
                                                    pm.as_f64().unwrap_or(0.0) / 100.0
                                                ),
                                            ));
                                            self.tickets.insert("pay_money".into(), pm);
                                            price_changed = true;
                                        }
                                    }
                                    _ => pause = self.opts.request_interval,
                                }
                            }
                        }
                        Sent::Throttled(ra, why) => {
                            outcome.set_exception(&why);
                            out(at(why.clone()));
                            self.throttle_sleep(ra, &why, out);
                        }
                        Sent::NonJson(r) => {
                            let m = summarize_non_json_response(
                                "创建订单接口",
                                r.status,
                                r.header("content-type"),
                            );
                            outcome.set_exception(&m);
                            out(at(m));
                            pause = self.opts.request_interval;
                        }
                        Sent::Failed(e) => {
                            outcome.set_exception(&e);
                            out(at(e));
                            pause = self.opts.request_interval;
                        }
                    }
                    attempt += 1;
                    if reprepare {
                        break;
                    }
                    if refresh_scheduler.tick() {
                        if let Err(e) = self.refresh_hot_and_warm(out) {
                            out(ev("status", format!("循环内项目详情复检失败（忽略）：{e}")));
                        }
                    }
                    if !pause.is_zero() {
                        std::thread::sleep(pause);
                    }
                }
            }
            if !reprepare {
                let reason = format_retry_reason(&outcome);
                out(ev("status", format!("本轮创建订单未成功，{reason}")));
                out(ev("status", format_reprepare_reason(&reason)));
            }
        }
        Ok(BuyOutcome::Stopped)
    }
}
