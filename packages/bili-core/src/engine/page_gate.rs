//! Mobile ticket-page availability gate (port of `task/page_gate.py`) and the
//! start-time countdown (`wait_until_start`).
use crate::engine::helpers::{format_countdown, parse_beijing_time};
use crate::net::BiliClient;
use serde_json::{json, Value};
use std::time::Duration;

pub const MOBILE_USER_AGENT: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
pub const BUY_BUTTON_TEXTS: [&str; 2] = ["立即购票", "立即购买"];
pub const WARMUP_AT_SECONDS: f64 = 5.0;

pub fn mobile_ticket_page_url(mall_base: &str, project_id: &str) -> Result<String, String> {
    match project_id.trim().parse::<i64>() {
        Ok(id) if id > 0 => Ok(format!(
            "{mall_base}/neul-next/ticket-renovation/detail.html?id={id}"
        )),
        _ => Err("抢票链接缺少有效的活动 id".into()),
    }
}

/// Normalize any bilibili.com detail link to the canonical mobile ticket page.
pub fn normalize_mobile_ticket_page_url(mall_base: &str, raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    if raw.is_empty() {
        return Ok(String::new());
    }
    let rest = raw
        .strip_prefix("https://")
        .or_else(|| raw.strip_prefix("http://"))
        .ok_or("抢票链接必须是完整的 http(s) 活动链接")?;
    let host_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let host = rest[..host_end]
        .split(':')
        .next()
        .unwrap_or("")
        .to_lowercase();
    if host.is_empty() {
        return Err("抢票链接必须是完整的 http(s) 活动链接".into());
    }
    if !host.ends_with("bilibili.com") {
        return Err("抢票链接必须属于 bilibili.com".into());
    }
    let query = rest[host_end..]
        .split('#')
        .next()
        .unwrap_or("")
        .split_once('?')
        .map(|(_, q)| q)
        .unwrap_or("");
    let get = |k: &str| {
        query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .find(|(a, _)| *a == k)
            .map(|(_, v)| v.to_string())
    };
    mobile_ticket_page_url(
        mall_base,
        &get("id").or_else(|| get("project_id")).unwrap_or_default(),
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct TicketPageAvailability {
    pub url: String,
    pub ready: bool,
    pub status_code: Option<u16>,
    pub matched_text: Option<String>,
    pub error: Option<String>,
}

impl TicketPageAvailability {
    pub fn message(&self) -> String {
        if self.ready {
            return format!(
                "购票页校验：检测到「{}」，允许开始抢票。",
                self.matched_text.as_deref().unwrap_or("立即购票")
            );
        }
        if let Some(e) = &self.error {
            return format!("购票页校验请求失败，继续等待：{e}");
        }
        "购票页校验：尚未检测到「立即购票」。".into()
    }
}

/// Fetch the mobile page (HTML) and look for the buy button; fall back to the
/// page-state API (`/mall-search-items/items_detail/info`, `canClick`).
pub fn check_ticket_page_availability(
    c: &BiliClient,
    cookie_header: &str,
    page_url: &str,
) -> TicketPageAvailability {
    let mall = &c.endpoints.mall;
    let url = match normalize_mobile_ticket_page_url(
        mall,
        &page_url.replace("https://mall.bilibili.com", "https://mall.bilibili.com"),
    ) {
        Ok(u) if !u.is_empty() => u,
        Ok(_) => return fail(page_url, "缺少购票页链接".into()),
        Err(_) if page_url.starts_with(mall.as_str()) => page_url.to_string(),
        Err(e) => return fail(page_url, e),
    };
    let headers = [
        (
            "accept",
            "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
        ),
        ("referer", url.as_str()),
        ("user-agent", MOBILE_USER_AGENT),
        ("cookie", cookie_header),
    ];
    let resp = match c
        .get_with(&url, &headers)
        .and_then(|r| r.error_for_status())
    {
        Ok(r) => r,
        Err(e) => return fail(&url, e.to_string()),
    };
    for t in BUY_BUTTON_TEXTS {
        if resp.body.contains(t) {
            return TicketPageAvailability {
                url,
                ready: true,
                status_code: Some(resp.status),
                matched_text: Some(t.into()),
                error: None,
            };
        }
    }
    let pid: i64 = url
        .rsplit("id=")
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let state_headers = [
        ("accept", "application/json, text/plain, */*"),
        ("origin", "https://mall.bilibili.com"),
        ("referer", url.as_str()),
        ("user-agent", MOBILE_USER_AGENT),
        ("cookie", cookie_header),
    ];
    let state = c
        .post_json_with(
            &format!("{mall}/mall-search-items/items_detail/info"),
            &json!({"itemsId": pid, "itemsDetailPageType": 3}),
            &state_headers,
        )
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json().map(|v| (r.status, v)));
    match state {
        Err(e) => fail(&url, format!("购票页状态请求失败：{e}")),
        Ok((_, v)) if !v.get("data").map(Value::is_object).unwrap_or(false) => {
            let code = v
                .get("code")
                .or_else(|| v.get("errno"))
                .map(|c| c.to_string())
                .unwrap_or("unknown".into());
            let msg = crate::engine::helpers::extract_response_message(&v);
            fail(
                &url,
                format!(
                    "购票页状态响应缺少 data（code={code}, message={}）",
                    if msg.is_empty() { "无" } else { &msg }
                ),
            )
        }
        Ok((st, v)) if v["data"]["canClick"] == json!(true) => TicketPageAvailability {
            url,
            ready: true,
            status_code: Some(st),
            matched_text: Some("立即购票（页面状态）".into()),
            error: None,
        },
        Ok((st, _)) => TicketPageAvailability {
            url,
            ready: false,
            status_code: Some(st),
            matched_text: None,
            error: None,
        },
    }
}

fn fail(url: &str, e: String) -> TicketPageAvailability {
    TicketPageAvailability {
        url: url.into(),
        ready: false,
        status_code: None,
        matched_text: None,
        error: Some(e),
    }
}

/// Result of one page check: (ready, message).
pub type PageCheck<'a> = &'a mut dyn FnMut() -> Result<(bool, String), String>;

/// Injectable clock for the countdown.
pub trait WaitClock {
    fn countdown_now(&self) -> f64;
    fn perf_counter(&self) -> f64;
    fn sleep(&self, d: Duration);
    fn time_source(&self) -> String {
        "local".into()
    }
    fn timeoffset(&self) -> f64 {
        0.0
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WaitEvent {
    pub message: Option<String>,
    pub countdown: Option<String>,
    pub countdown_seconds: Option<i64>,
    pub page_gate_timeout: bool,
}
fn msg(m: impl Into<String>) -> WaitEvent {
    WaitEvent {
        message: Some(m.into()),
        ..Default::default()
    }
}

fn run_page_check(check: PageCheck) -> (bool, String) {
    check().unwrap_or_else(|e| (false, format!("购票页校验请求失败，继续等待：{e}")))
}

fn wait_for_page_gate(
    clock: &dyn WaitClock,
    check: PageCheck,
    timeout: f64,
    poll: f64,
    out: &mut dyn FnMut(WaitEvent),
) -> bool {
    let deadline = clock.perf_counter() + timeout.max(1.0);
    loop {
        let (ready, m) = run_page_check(check);
        out(msg(m));
        if ready {
            return true;
        }
        let remaining = deadline - clock.perf_counter();
        if remaining <= 0.0 {
            out(WaitEvent {
                page_gate_timeout: true,
                ..msg("购票页校验超时，未检测到「立即购票」，本次抢票已终止。")
            });
            return false;
        }
        clock.sleep(Duration::from_secs_f64(poll.min(remaining)));
    }
}

pub struct WaitOptions {
    pub page_check_before_seconds: f64,
    pub page_timeout_seconds: f64,
    pub page_poll_interval_seconds: f64,
}
impl Default for WaitOptions {
    fn default() -> Self {
        Self {
            page_check_before_seconds: 0.0,
            page_timeout_seconds: 60.0,
            page_poll_interval_seconds: 0.5,
        }
    }
}

/// Returns `Ok(true)` when buying may start, `Ok(false)` on page-gate timeout.
pub fn wait_until_start(
    clock: &dyn WaitClock,
    time_start: &str,
    mut warmup: Option<&mut dyn FnMut() -> Result<Vec<String>, String>>,
    mut page_check: Option<PageCheck>,
    opts: &WaitOptions,
    out: &mut dyn FnMut(WaitEvent),
) -> Result<bool, String> {
    let before = opts.page_check_before_seconds.max(0.0);
    let timeout = opts.page_timeout_seconds.max(1.0);
    let poll = opts.page_poll_interval_seconds.max(0.1);
    if time_start.trim().is_empty() {
        if let Some(c) = page_check {
            out(msg("0) 未设置开始时间，正在等待购票页出现「立即购票」。"));
            return Ok(wait_for_page_gate(clock, c, timeout, poll, out));
        }
        return Ok(true);
    }
    out(msg("0) 等待开始时间"));
    out(msg(format!(
        "时间偏差已被设置为: {}秒（时间源: {}）",
        clock.timeoffset(),
        clock.time_source()
    )));
    let target = parse_beijing_time(time_start)
        .ok_or_else(|| format!("无法解析抢票时间: {time_start:?}"))? as f64;
    out(msg(format!(
        "计划抢票开始时间: {}",
        time_start.trim().replace('T', " ")
    )));
    let end = clock.perf_counter() + (target - clock.countdown_now());
    let (mut warmed, mut page_ready, mut next_check, mut last_cd) = (false, false, 0.0f64, None);
    loop {
        let remaining = end - clock.perf_counter();
        if remaining <= 0.0 {
            if let Some(c) = page_check.as_mut() {
                let (ready, m) = run_page_check(*c);
                out(msg(m));
                if !ready {
                    out(msg(
                        "抢票时间已到，仍未检测到「立即购票」，继续刷新购票页。",
                    ));
                    return Ok(wait_for_page_gate(clock, *c, timeout, poll, out));
                }
            }
            return Ok(true);
        }
        let cds = remaining.ceil().max(0.0) as i64;
        let text = format_countdown(remaining);
        if last_cd != Some(cds) {
            last_cd = Some(cds);
            out(WaitEvent {
                message: None,
                countdown: Some(text.clone()),
                countdown_seconds: Some(cds),
                page_gate_timeout: false,
            });
        }
        if !warmed && remaining <= WARMUP_AT_SECONDS {
            if let Some(w) = warmup.as_mut() {
                warmed = true;
                let msgs = w().unwrap_or_else(|e| vec![format!("预热/复检失败（忽略）：{e}")]);
                for m in msgs {
                    out(WaitEvent {
                        message: Some(m),
                        countdown: Some(text.clone()),
                        countdown_seconds: Some(cds),
                        page_gate_timeout: false,
                    });
                }
                continue;
            }
        }
        if let Some(c) = page_check.as_mut() {
            if !page_ready && remaining <= before && clock.perf_counter() >= next_check {
                next_check = clock.perf_counter() + poll;
                let (r, m) = run_page_check(*c);
                page_ready = r;
                out(WaitEvent {
                    message: Some(m),
                    countdown: Some(text),
                    countdown_seconds: Some(cds),
                    page_gate_timeout: false,
                });
                continue;
            }
        }
        clock.sleep(Duration::from_secs_f64(remaining.min(0.5)));
    }
}
