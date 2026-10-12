//! The buy loop (port of `task/buy.py::buy_stream`): wait → prepare → createV2
//! (retry / re-prepare / terminal) → payment info. Events are pushed to a callback
//! so CLI and the web API can stream them.
use crate::ctoken::{
    generate_browser_window_state, init_ctoken_state, sim_ctoken_state, BrowserWindowState,
};
use crate::helpers::*;
use crate::page_gate::{
    check_ticket_page_availability, mobile_ticket_page_url, wait_until_start, WaitClock,
    WaitOptions,
};
use crate::payment::{build_payment_result_with_fallback, PaymentResult};
use bili_auth::{cookies_header, Cookie};
use bili_core::ErrorCodes;
use bili_http::{errno, BiliClient, HttpError};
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
}

fn ev(kind: &'static str, m: impl Into<String>) -> BuyEvent {
    BuyEvent {
        kind,
        message: Some(m.into()),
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

#[derive(Debug, Clone)]
pub struct BuyOptions {
    pub time_start: String,
    pub retry_limit: usize,
    pub batch_size: usize,
    pub request_interval: Duration,
    pub rate_limit_delay: Duration,
    pub max_rounds: Option<usize>,
    pub page_gate: Option<PageGateOptions>,
}
impl Default for BuyOptions {
    fn default() -> Self {
        Self {
            time_start: String::new(),
            retry_limit: DEFAULT_CREATE_RETRY_LIMIT,
            batch_size: DEFAULT_CREATE_REQUEST_BATCH_SIZE,
            request_interval: Duration::from_millis(1000),
            rate_limit_delay: Duration::from_millis(300),
            max_rounds: None,
            page_gate: None,
        }
    }
}

/// Default wait clock backed by the calibrated [`bili_time::TimeUtil`].
pub struct TimeUtilClock<'a> {
    pub time: &'a bili_time::TimeUtil,
    start: Instant,
}
impl<'a> TimeUtilClock<'a> {
    pub fn new(time: &'a bili_time::TimeUtil) -> Self {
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

pub struct Buyer<'a> {
    pub client: &'a BiliClient,
    pub opts: BuyOptions,
    pub running: Arc<AtomicBool>,
    /// Calibrated reference time in ms.
    pub now_ms: Box<dyn Fn() -> i64 + 'a>,
    pub wait_clock: &'a dyn WaitClock,
    tickets: Map<String, Value>,
    window: BrowserWindowState,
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
        Ok(Self {
            client,
            opts,
            running: Arc::new(AtomicBool::new(true)),
            now_ms,
            wait_clock,
            tickets: t,
            window: generate_browser_window_state(),
        })
    }

    pub fn tickets(&self) -> &Map<String, Value> {
        &self.tickets
    }
    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn run(&mut self, out: &mut dyn FnMut(BuyEvent)) -> Result<BuyOutcome, String> {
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
        if !ok {
            return Ok(BuyOutcome::PageGateTimeout);
        }

        let show = self.client.endpoints.show.clone();
        let mall = self.client.endpoints.mall.clone();
        let retry_limit = self.opts.retry_limit.max(1);
        let mut token_payload = build_token_payload(&self.tickets);
        let mut rounds = 0usize;
        while self.is_running() {
            if let Some(m) = self.opts.max_rounds {
                if rounds >= m {
                    return Ok(BuyOutcome::RoundsExhausted);
                }
            }
            rounds += 1;
            // ---- prepare ----
            let t0 = (self.now_ms)();
            let href = format!("{mall}/neul-next/ticket-renovation/detail.html?id={pid}");
            let state = init_ctoken_state(
                self.window,
                fastrand::i64(2..=10),
                bili_http::DESKTOP_UA.len() as i64,
                href.len() as i64,
                4.0,
                t0,
                t0,
            );
            out(ev("stage", "开始准备订单"));
            token_payload["token"] = json!(state.snapshot(t0).generate_prepare_ctoken());
            let prep = match self.client.post_json(
                &format!("{show}/api/ticket/order/prepare?project_id={pid}"),
                &token_payload,
            ) {
                Ok(r) => match r.json() {
                    Ok(v) => v,
                    Err(_) => {
                        out(ev(
                            "status",
                            summarize_non_json_response(
                                "订单准备接口",
                                r.status,
                                r.header("content-type"),
                            ),
                        ));
                        self.sleep_interval();
                        continue;
                    }
                },
                Err(HttpError::RateLimited(_)) => {
                    std::thread::sleep(self.opts.rate_limit_delay);
                    out(ev(
                        "status",
                        format_reprepare_reason("订单准备阶段触发 HTTP 429"),
                    ));
                    continue;
                }
                Err(e) => {
                    out(ev("status", format!("订单准备请求异常: {e}")));
                    self.sleep_interval();
                    continue;
                }
            };
            out(ev("status", format_status_result("订单准备结果", &prep)));
            let Some(order_token) = extract_prepare_token(Some(&prep)) else {
                out(ev(
                    "status",
                    format_reprepare_reason("订单准备未返回有效 token"),
                ));
                self.sleep_interval();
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
                while attempt <= batch_end {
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
                    let mut sleep_after = false;
                    match self.client.post_json(&url, &payload) {
                        Ok(resp) => match resp.json() {
                            Ok(ret) => {
                                let err = errno(&ret).unwrap_or(-1);
                                outcome.set_response(err, ret.clone());
                                if is_create_success(&ret, err) {
                                    out(BuyEvent {
                                        kind: "success",
                                        message: Some("创建订单成功".into()),
                                        attempt_current: Some(attempt),
                                        attempt_total: Some(retry_limit),
                                        ..Default::default()
                                    });
                                    let order_id =
                                        extract_order_id(Some(&ret)).unwrap_or(Value::Null);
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
                                if err == 100051 {
                                    out(ev("status", format_reprepare_reason("token过期")));
                                    reprepare = true;
                                } else {
                                    if err == 100034 {
                                        if let Some(pm) = ret.pointer("/data/pay_money").cloned() {
                                            out(ev(
                                                "status",
                                                format!(
                                                    "更新票价为：{}",
                                                    pm.as_f64().unwrap_or(0.0) / 100.0
                                                ),
                                            ));
                                            self.tickets.insert("pay_money".into(), pm);
                                        }
                                    }
                                    sleep_after = true;
                                }
                            }
                            Err(e) => {
                                outcome.set_exception(&e);
                                out(at(summarize_non_json_response(
                                    "创建订单接口",
                                    resp.status,
                                    resp.header("content-type"),
                                )));
                            }
                        },
                        Err(HttpError::RateLimited(_)) => {
                            outcome.set_exception("请求被限流(HTTP 429)");
                            out(at(format!(
                                "请求被限流(HTTP 429)，延迟 {}ms 后继续",
                                self.opts.rate_limit_delay.as_millis()
                            )));
                            std::thread::sleep(self.opts.rate_limit_delay);
                            attempt += 1;
                            continue;
                        }
                        Err(e) => {
                            outcome.set_exception(&e);
                            out(at(e.to_string()));
                        }
                    }
                    attempt += 1;
                    if reprepare {
                        break;
                    }
                    if sleep_after {
                        self.sleep_interval();
                    }
                }
                // a changed pay_money must be reflected in the next batch payload
            }
            if !reprepare {
                let reason = format_retry_reason(&outcome);
                out(ev("status", format!("本轮创建订单未成功，{reason}")));
                out(ev("status", format_reprepare_reason(&reason)));
            }
        }
        Ok(BuyOutcome::Stopped)
    }

    fn sleep_interval(&self) {
        std::thread::sleep(self.opts.request_interval)
    }
}
