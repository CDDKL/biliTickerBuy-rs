//! Shared purchase runtime used by `btb-server` and any app built on `bili-core`.
//!
//! This module owns the mapping from persisted settings + API overrides to
//! concrete HTTP clients, buy options, calibrated clocks and notification
//! delivery so the two entry points cannot drift.
use crate::engine::config::RuntimeSettings;
use crate::engine::flow::{
    BuyEvent, BuyOptions, BuyOutcome, Buyer, PageGateOptions, TimeUtilClock,
};
use crate::engine::helpers::parse_beijing_time;
use crate::engine::throttle::SharedLimiter;
use crate::net::{
    build_task_proxy_list, BiliClient, BiliClientOptions, Endpoints, H2ClientOptions, TimeUtil,
};
use crate::notify::{NotifierManager, NotifyEndpoints};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

/// Resolved per-run parameters shared by runtime overrides and server task requests.
#[derive(Debug, Clone, PartialEq)]
pub struct RunParams {
    pub time_start: String,
    pub interval_ms: u64,
    pub retry_limit: usize,
    pub max_rounds: Option<usize>,
    pub notify: bool,
    pub prearm: bool,
}

/// Optional overrides applied on top of persisted [`RuntimeSettings`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RunOverrides {
    pub time_start: Option<String>,
    pub interval_ms: Option<u64>,
    pub retry_limit: Option<usize>,
    pub max_rounds: Option<usize>,
    pub notify: Option<bool>,
    pub prearm: Option<bool>,
}

impl RunOverrides {
    /// Resolves overrides against persisted settings defaults.
    pub fn resolve(&self, settings: &RuntimeSettings) -> RunParams {
        RunParams {
            time_start: self
                .time_start
                .as_deref()
                .unwrap_or("")
                .trim()
                .to_string(),
            interval_ms: self.interval_ms.unwrap_or(settings.request_interval_ms).max(1),
            retry_limit: self.retry_limit.unwrap_or(settings.retry_limit).max(1),
            max_rounds: self.max_rounds,
            notify: self.notify.unwrap_or(true),
            prearm: self.prearm.unwrap_or(true),
        }
    }

    /// Validates the optional Beijing start-time override before any network work.
    pub fn validate(&self) -> Result<(), String> {
        let value = self.time_start.as_deref().unwrap_or("").trim();
        if !value.is_empty() && parse_beijing_time(value).is_none() {
            return Err("时间格式错误，应为 YYYY-MM-DD HH:MM:SS".into());
        }
        Ok(())
    }
}

impl RunParams {
    /// Validates the resolved start time (`YYYY-MM-DD HH:MM:SS`, empty = now).
    pub fn validate(&self) -> Result<(), String> {
        if !self.time_start.is_empty()
            && parse_beijing_time(&self.time_start).is_none()
        {
            return Err("时间格式错误，应为 YYYY-MM-DD HH:MM:SS".into());
        }
        Ok(())
    }
}

/// Builds the effective proxy list from persisted settings; rejects an empty pool.
pub fn effective_proxies(settings: &RuntimeSettings) -> Result<Vec<String>, String> {
    let proxies = build_task_proxy_list(
        Some(settings.proxy_string.as_str()),
        settings.proxy_include_direct,
    );
    if proxies.is_empty() {
        return Err("已关闭直连，请至少配置一个代理。".into());
    }
    Ok(proxies)
}

/// Builds a blocking HTTP client with proxy pool, cooldown and H2 factory options.
pub fn build_client(
    endpoints: &Endpoints,
    settings: &RuntimeSettings,
    proxies: &[String],
) -> Result<BiliClient, String> {
    let fanout = settings.local_fanout_enabled();
    let proxy_string = if proxies.is_empty() {
        "none".to_string()
    } else {
        proxies.join(",")
    };
    let options = BiliClientOptions {
        proxy: proxy_string,
        proxy_failure_threshold: settings.proxy_failure_threshold,
        proxy_cooldown_seconds: settings.proxy_cooldown_seconds,
        h2_client_factory: if fanout {
            Some(crate::net::local_fanout_h2_factory())
        } else {
            None
        },
        h2_client_options: H2ClientOptions {
            proxy_pool: fanout.then(|| proxies.to_vec()),
            connections_per_source_ip: settings.h2_connections_per_source_ip,
            ..Default::default()
        },
        ..Default::default()
    };
    BiliClient::with_options(endpoints.clone(), options).map_err(|e| e.to_string())
}

/// Builds optional mobile page-gate options from persisted settings.
pub fn page_gate_options(settings: &RuntimeSettings) -> Option<PageGateOptions> {
    if !settings.wait_for_buy_button {
        return None;
    }
    Some(PageGateOptions {
        page_url: settings.buy_page_url.clone(),
        timeout_seconds: settings.buy_page_timeout_seconds,
        check_before_seconds: settings.buy_page_check_before_seconds,
        poll_interval_seconds: 0.5,
    })
}

/// Builds per-task buy options from persisted settings and resolved run params.
pub fn build_buy_options(
    settings: &RuntimeSettings,
    params: &RunParams,
    limiter: Arc<SharedLimiter>,
    gap: Duration,
) -> BuyOptions {
    BuyOptions {
        time_start: params.time_start.clone(),
        retry_limit: params.retry_limit.max(1),
        batch_size: settings.create_request_batch_size,
        request_interval: gap,
        rate_limit_delay: Duration::from_millis(settings.rate_limit_delay_ms),
        min_request_gap: gap,
        limiter: Some(limiter),
        max_rounds: params.max_rounds,
        page_gate: page_gate_options(settings),
        prearm: params.prearm,
        refresh_interval_min_count: settings.refresh_interval_min_count,
        refresh_interval_max_count: settings.refresh_interval_max_count,
        create_request_proxy_strategy: if settings.local_fanout_enabled() {
            "local_fanout".to_string()
        } else {
            "standard".to_string()
        },
        h2_connections_per_source_ip: settings.h2_connections_per_source_ip,
        ..Default::default()
    }
}

/// Creates a calibrated clock configured with the given NTP servers.
pub fn prepare_time(show_base: &str, ntp_servers: Vec<String>) -> TimeUtil {
    let mut time = TimeUtil::new(show_base);
    time.ntp_servers = ntp_servers;
    time
}

/// Synchronizes the clock when NTP is enabled, returning the log line to emit.
pub fn sync_time(time: &mut TimeUtil, client: &BiliClient, use_local_time: bool) -> Option<String> {
    if use_local_time || time.ntp_servers.is_empty() {
        return None;
    }
    time.sync_time(Some(client));
    Some(format!(
        "时间同步：{} offset={:.3}s",
        time.time_source, time.timeoffset
    ))
}

/// Runs the purchase flow with a calibrated clock, forwarding events to `emit`.
pub fn run_buy_with_time(
    client: &BiliClient,
    cfg: Value,
    opts: BuyOptions,
    time: &TimeUtil,
    running: Arc<AtomicBool>,
    emit: &mut dyn FnMut(BuyEvent),
) -> Result<BuyOutcome, String> {
    let wait = TimeUtilClock::new(time);
    let mut buyer = Buyer::new(
        client,
        cfg,
        opts,
        Box::new(|| time.current_time_ms()),
        &wait,
    )?;
    buyer.running = running;
    buyer.run(emit)
}

/// Returns a human-readable Chinese summary line for a finished buy outcome.
pub fn outcome_summary(outcome: &BuyOutcome) -> String {
    match outcome {
        BuyOutcome::Success {
            order_id, payment, ..
        } => format!(
            "抢票成功：订单 {order_id}，支付链接：{}",
            payment
                .payment_code_url
                .as_deref()
                .or(Some(payment.payment_qr_url.as_str()))
                .unwrap_or("（无）")
        ),
        BuyOutcome::Terminal { err, message, .. } => format!("任务结束：[{err}] {message}"),
        BuyOutcome::PageGateTimeout => "任务结束：页面开放检测超时".into(),
        BuyOutcome::Stopped => "任务结束：已停止".into(),
        BuyOutcome::RoundsExhausted => "任务结束：重试轮次已用完".into(),
    }
}

/// Sends the success push notification to all configured channels.
pub fn send_success_notifications(
    settings: &RuntimeSettings,
    endpoints: &NotifyEndpoints,
    title: &str,
    message: &str,
) -> Vec<(String, bool)> {
    let manager = NotifierManager::from_config(&settings.notifier, endpoints.clone());
    if manager.names().is_empty() {
        return vec![];
    }
    let (retries, backoff) = settings.notifier.retry_params();
    manager.send_all_sync(title, message, retries, backoff)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Resolves runtime overrides over persisted defaults with clamping.
    #[test]
    fn overrides_use_settings_defaults_and_clamp() {
        let settings = RuntimeSettings::defaults();
        let params = RunOverrides {
            interval_ms: Some(0),
            retry_limit: Some(0),
            ..Default::default()
        }
        .resolve(&settings);
        assert_eq!(params.interval_ms, 1);
        assert_eq!(params.retry_limit, 1);
        assert_eq!(params.time_start, "");
        assert!(params.notify);
        assert!(params.prearm);
        assert!(params.validate().is_ok());
    }

    /// Rejects malformed start-time overrides before the run starts.
    #[test]
    fn rejects_invalid_start_time() {
        let err = RunOverrides {
            time_start: Some("2026/12/15".into()),
            ..Default::default()
        }
        .validate()
        .unwrap_err();
        assert!(err.contains("时间格式错误"));
    }

    /// Builds direct and proxy lists from persisted settings, rejecting disabled direct.
    #[test]
    fn effective_proxies_respects_include_direct() {
        let mut settings = RuntimeSettings::defaults();
        assert_eq!(
            effective_proxies(&settings).unwrap(),
            vec!["none".to_string()]
        );
        settings.proxy_string = "http://127.0.0.1:8080".into();
        assert_eq!(
            effective_proxies(&settings).unwrap(),
            vec!["none".to_string(), "http://127.0.0.1:8080".to_string()]
        );
        settings.proxy_include_direct = false;
        assert_eq!(
            effective_proxies(&settings).unwrap(),
            vec!["http://127.0.0.1:8080".to_string()]
        );
        settings.proxy_string.clear();
        assert!(effective_proxies(&settings).is_err());
    }

    /// Maps the wait-for-buy-button setting to page-gate options.
    #[test]
    fn page_gate_is_optional() {
        let mut settings = RuntimeSettings::defaults();
        assert!(page_gate_options(&settings).is_none());
        settings.wait_for_buy_button = true;
        settings.buy_page_url = "https://mall.bilibili.com/x".into();
        let gate = page_gate_options(&settings).expect("gate enabled");
        assert_eq!(gate.page_url, "https://mall.bilibili.com/x");
    }
}
