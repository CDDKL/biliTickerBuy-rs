//! Ticket config JSON and persisted runtime/notifier settings shared by all binaries.
use crate::notify::NotifierConfig;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

/// Ticket task config (JSON produced by the configuration tab).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TicketConfig(Value);

impl TicketConfig {
    /// Parses and validates a config JSON string.
    pub fn from_json(s: &str) -> Result<Self, String> {
        let value: Value =
            serde_json::from_str(s).map_err(|e| format!("解析配置文件失败：{e}"))?;
        let cfg = Self(value);
        cfg.validate()?;
        Ok(cfg)
    }

    /// Reads and validates a config JSON file from disk.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, String> {
        let path = path.as_ref();
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("读取配置文件失败 {}: {e}", path.display()))?;
        Self::from_json(&raw).map_err(|e| e.to_string())
    }

    /// Borrows the raw config value passed to the purchase engine.
    pub fn value(&self) -> &Value {
        &self.0
    }

    /// Consumes the wrapper and returns the raw config value.
    pub fn into_value(self) -> Value {
        self.0
    }

    /// Rejects configs that cannot represent a ticket order before any network call.
    pub fn validate(&self) -> Result<(), String> {
        let Some(obj) = self.0.as_object() else {
            return Err("配置必须是 JSON 对象".into());
        };
        if !obj.contains_key("project_id") && !obj.contains_key("projectId") {
            return Err("配置缺少必要字段：project_id".into());
        }
        for key in ["screen_id", "sku_id", "count"] {
            if !obj.contains_key(key) {
                return Err(format!("配置缺少必要字段：{key}"));
            }
        }
        let count = self
            .0
            .get("count")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if count == 0 {
            return Err("配置字段 count 必须大于 0".into());
        }
        Ok(())
    }
}

/// Settings keys are the `NotifierConfig` db keys (camelCase, same as the Python app).
pub fn setting_keys() -> Vec<String> {
    serde_json::to_value(NotifierConfig::default())
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

/// Additional persisted runtime/proxy settings (camelCase db keys mirrored from
/// the upstream app's `ConfigDB` / `BuyConfig`).
pub const MISC_DEFAULTS: &[(&str, &str)] = &[
    ("https_proxy", ""),
    ("proxyApiUrl", ""),
    ("proxyApiProtocol", "auto"),
    ("proxyAssignmentStrategy", "balanced"),
    ("proxyIncludeDirect", "true"),
    ("clashProxyMaxPorts", "3"),
    ("queueConcurrencyLimit", "0"),
    ("h2ConnectionsPerSourceIp", "3"),
    ("createRequestProxyStrategy", "standard"),
    ("proxyMaxConsecutiveFailures", "10"),
    ("proxyCooldownSeconds", "60"),
    ("proxyBackoffMaxSeconds", "240"),
    ("refreshIntervalMinCount", "10"),
    ("refreshIntervalMaxCount", "30"),
    ("requestInterval", "1000"),
    ("createRetryLimit", "20"),
    ("createRequestBatchSize", "1"),
    ("rateLimitDelayMs", "300"),
    ("buyPageCheckBeforeSeconds", "5"),
    ("buyPageTimeoutSeconds", "60"),
    ("showQrcode", "true"),
    ("autoOpenPaymentUrl", "false"),
    ("useLocalToken", "false"),
    ("waitForBuyButton", "false"),
    ("buyPageUrl", ""),
    ("logLevel", "standard"),
    ("useLocalTime", "false"),
    ("startDelayMs", "0"),
];

/// Parses one misc default literal into its JSON value.
pub fn misc_default_value(raw: &str) -> Value {
    match raw {
        "true" => json!(true),
        "false" => json!(false),
        _ => match raw.parse::<i64>() {
            Ok(n) => json!(n),
            Err(_) => json!(raw),
        },
    }
}

/// Returns whether a key belongs to the notifier settings.
pub fn is_notify_key(key: &str) -> bool {
    setting_keys().iter().any(|k| k == key)
}

/// Returns whether a key belongs to the misc/proxy runtime settings.
pub fn is_misc_key(key: &str) -> bool {
    MISC_DEFAULTS.iter().any(|(k, _)| *k == key)
}

/// Splits a multiline/comma-separated proxy input into trimmed entries.
pub fn split_proxy_lines(text: &str) -> Vec<String> {
    text.split(|c| c == '\n' || c == '\r' || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Normalizes proxy text to the comma-separated persisted form.
pub fn normalize_proxy_text(text: &str) -> String {
    split_proxy_lines(text).join(",")
}

/// Normalizes the UI protocol choice (`auto` / `http` / `socks5`).
pub fn normalize_protocol_choice(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        "http" => "http".to_string(),
        "socks" | "socks5" => "socks5".to_string(),
        _ => "auto".to_string(),
    }
}

/// Validates and normalizes one misc setting value before persistence.
pub fn validate_misc_setting(key: &str, value: &Value) -> Result<Value, String> {
    let string_value = || -> Result<String, String> {
        value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("设置格式错误：{key} 需要字符串"))
    };
    let bool_value = || -> Result<bool, String> {
        value
            .as_bool()
            .ok_or_else(|| format!("设置格式错误：{key} 需要布尔值"))
    };
    let int_value = || -> Result<i64, String> {
        value
            .as_i64()
            .ok_or_else(|| format!("设置格式错误：{key} 需要整数"))
    };
    match key {
        "https_proxy" => Ok(json!(normalize_proxy_text(&string_value()?))),
        "proxyApiUrl" => Ok(json!(string_value()?.trim())),
        "proxyApiProtocol" => Ok(json!(normalize_protocol_choice(&string_value()?))),
        "proxyAssignmentStrategy" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "balanced" | "queue" | "local_fanout") {
                lowered
            } else {
                "balanced".to_string()
            };
            Ok(json!(normalized))
        }
        "createRequestProxyStrategy" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "standard" | "local_fanout") {
                lowered
            } else {
                "standard".to_string()
            };
            Ok(json!(normalized))
        }
        "buyPageUrl" => Ok(json!(string_value()?.trim())),
        "logLevel" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "simple" | "standard" | "debug") {
                lowered
            } else {
                "standard".to_string()
            };
            Ok(json!(normalized))
        }
        "proxyIncludeDirect" | "showQrcode" | "autoOpenPaymentUrl" | "useLocalToken"
        | "waitForBuyButton" | "useLocalTime" => Ok(json!(bool_value()?)),
        "queueConcurrencyLimit" | "rateLimitDelayMs" | "buyPageCheckBeforeSeconds"
        | "startDelayMs" => Ok(json!(int_value()?.max(0))),
        "refreshIntervalMinCount" | "refreshIntervalMaxCount" => Ok(json!(int_value()?.max(0))),
        "h2ConnectionsPerSourceIp" | "proxyMaxConsecutiveFailures" | "proxyCooldownSeconds"
        | "proxyBackoffMaxSeconds" | "requestInterval" | "createRetryLimit"
        | "createRequestBatchSize" | "buyPageTimeoutSeconds" => Ok(json!(int_value()?.max(1))),
        "clashProxyMaxPorts" => Ok(json!(int_value()?.clamp(1, 64))),
        _ => Err(format!("未知设置项：{key}")),
    }
}

/// Reads a stored string setting, falling back to `MISC_DEFAULTS`.
pub fn setting_string(get: &dyn Fn(&str) -> Option<Value>, key: &str) -> String {
    get(key)
        .and_then(|v| v.as_str().map(str::to_string))
        .or_else(|| {
            MISC_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_string())
        })
        .unwrap_or_default()
}

/// Reads a stored integer setting, falling back to `MISC_DEFAULTS`.
pub fn setting_i64(get: &dyn Fn(&str) -> Option<Value>, key: &str) -> i64 {
    get(key).and_then(|v| v.as_i64()).or_else(|| {
        MISC_DEFAULTS
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v.parse::<i64>().ok())
    })
    .unwrap_or_default()
}

/// Reads a stored boolean setting, falling back to `MISC_DEFAULTS`.
pub fn setting_bool(get: &dyn Fn(&str) -> Option<Value>, key: &str) -> bool {
    get(key)
        .and_then(|v| v.as_bool())
        .or_else(|| {
            MISC_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| *v == "true")
        })
        .unwrap_or(false)
}

/// Loads notifier settings from a lookup function with defaults for missing keys.
pub fn notifier_config_from(get: &dyn Fn(&str) -> Option<Value>) -> NotifierConfig {
    let mut v = serde_json::to_value(NotifierConfig::default()).unwrap();
    for k in setting_keys() {
        if let Some(x) = get(&k) {
            v[&k] = x;
        }
    }
    serde_json::from_value(v).unwrap_or_default()
}

/// Builds the full persisted settings document (notify defaults + misc keys).
pub fn settings_document(get: &dyn Fn(&str) -> Option<Value>) -> Value {
    let mut v = serde_json::to_value(notifier_config_from(get)).unwrap();
    for (k, raw) in MISC_DEFAULTS {
        let val = if let Some(stored) = get(k) {
            stored
        } else {
            misc_default_value(raw)
        };
        v[*k] = val;
    }
    v
}

/// Effective runtime settings parsed from persisted keys (and defaults).
#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeSettings {
    pub proxy_string: String,
    pub proxy_include_direct: bool,
    pub proxy_assignment_strategy: String,
    pub queue_concurrency_limit: i64,
    pub clash_proxy_max_ports: i64,
    pub h2_connections_per_source_ip: usize,
    pub create_request_proxy_strategy: String,
    pub proxy_failure_threshold: u32,
    pub proxy_cooldown_seconds: f64,
    pub proxy_backoff_max_seconds: f64,
    pub refresh_interval_min_count: i64,
    pub refresh_interval_max_count: i64,
    pub request_interval_ms: u64,
    pub retry_limit: usize,
    pub create_request_batch_size: usize,
    pub rate_limit_delay_ms: u64,
    pub buy_page_check_before_seconds: f64,
    pub buy_page_timeout_seconds: f64,
    pub wait_for_buy_button: bool,
    pub buy_page_url: String,
    pub use_local_time: bool,
    pub notifier: NotifierConfig,
}

impl RuntimeSettings {
    /// Returns settings with every default value.
    pub fn defaults() -> Self {
        Self::from_lookup(&|_| None)
    }

    /// Parses effective runtime settings from a persisted key lookup.
    pub fn from_lookup(get: &dyn Fn(&str) -> Option<Value>) -> Self {
        // Local accessors keep each setting read on one line with its default fallback.
        let s = |key: &str| setting_string(get, key);
        let i = |key: &str| setting_i64(get, key);
        let b = |key: &str| setting_bool(get, key);
        Self {
            proxy_string: s("https_proxy"),
            proxy_include_direct: b("proxyIncludeDirect"),
            proxy_assignment_strategy: s("proxyAssignmentStrategy"),
            queue_concurrency_limit: i("queueConcurrencyLimit").max(0),
            clash_proxy_max_ports: i("clashProxyMaxPorts").clamp(1, 64),
            h2_connections_per_source_ip: i("h2ConnectionsPerSourceIp").max(1) as usize,
            create_request_proxy_strategy: s("createRequestProxyStrategy"),
            proxy_failure_threshold: i("proxyMaxConsecutiveFailures").max(1) as u32,
            proxy_cooldown_seconds: i("proxyCooldownSeconds").max(1) as f64,
            proxy_backoff_max_seconds: i("proxyBackoffMaxSeconds").max(1) as f64,
            refresh_interval_min_count: i("refreshIntervalMinCount").max(0),
            refresh_interval_max_count: i("refreshIntervalMaxCount").max(0),
            request_interval_ms: i("requestInterval").max(1) as u64,
            retry_limit: i("createRetryLimit").max(1) as usize,
            create_request_batch_size: i("createRequestBatchSize").max(1) as usize,
            rate_limit_delay_ms: i("rateLimitDelayMs").max(0) as u64,
            buy_page_check_before_seconds: i("buyPageCheckBeforeSeconds").max(0) as f64,
            buy_page_timeout_seconds: i("buyPageTimeoutSeconds").max(1) as f64,
            wait_for_buy_button: b("waitForBuyButton"),
            buy_page_url: s("buyPageUrl"),
            use_local_time: b("useLocalTime"),
            notifier: notifier_config_from(get),
        }
    }

    /// Returns whether tasks should use the local fan-out create strategy.
    pub fn local_fanout_enabled(&self) -> bool {
        self.proxy_assignment_strategy == "local_fanout"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the transparent config wrapper keeps fields required by the buyer.
    #[test]
    fn keeps_unknown_fields() {
        let c = TicketConfig::from_json(
            r#"{"project_id":1,"screen_id":2,"sku_id":3,"count":2,"buyer":"x"}"#,
        )
        .unwrap();
        assert_eq!(c.value()["count"], json!(2));
        assert_eq!(c.value()["buyer"], json!("x"));
    }

    /// Rejects configs missing required order fields or with zero quantity.
    #[test]
    fn rejects_incomplete_config() {
        assert!(TicketConfig::from_json(r#"{"project_id":1}"#).is_err());
        assert!(TicketConfig::from_json(
            r#"{"project_id":1,"screen_id":2,"sku_id":3,"count":0}"#
        )
        .is_err());
    }

    /// Verifies runtime defaults, persisted overrides, and fan-out detection.
    #[test]
    fn runtime_settings_merge_defaults_and_overrides() {
        let defaults = RuntimeSettings::defaults();
        assert_eq!(defaults.request_interval_ms, 1000);
        assert!(defaults.proxy_include_direct);
        assert!(!defaults.local_fanout_enabled());
        let get = |key: &str| match key {
            "proxyAssignmentStrategy" => Some(json!("local_fanout")),
            "https_proxy" => Some(json!("http://a:1,http://b:2")),
            "requestInterval" => Some(json!(250)),
            _ => None,
        };
        let custom = RuntimeSettings::from_lookup(&get);
        assert!(custom.local_fanout_enabled());
        assert_eq!(custom.proxy_string, "http://a:1,http://b:2");
        assert_eq!(custom.request_interval_ms, 250);
    }

    /// Verifies one misc setting validation path accepts and normalizes expected values.
    #[test]
    fn validates_misc_settings() {
        assert_eq!(
            validate_misc_setting("https_proxy", &json!("http://a:1\nhttp://b:2")).unwrap(),
            json!("http://a:1,http://b:2")
        );
        assert_eq!(
            validate_misc_setting("clashProxyMaxPorts", &json!(100)).unwrap(),
            json!(64)
        );
        assert!(validate_misc_setting("unknown", &json!(1)).is_err());
    }
}
