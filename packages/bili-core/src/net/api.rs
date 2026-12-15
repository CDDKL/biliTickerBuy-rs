//! Proxy provider API URL building, response parsing and proxy connectivity
//! testing helpers (port of `util/proxy/ProxyApiProvider.py`).
//!
//! The Python implementation fills provider-specific defaults into the API
//! URL, downloads the response and normalizes JSON, XML, CSV and plain-text
//! proxy formats into `scheme://[user:pass@]host:port` strings with optional
//! TTL metadata records.

use regex::Regex;
use serde_json::{Map, Value};
use std::sync::OnceLock;
use std::time::Duration;

/// Error produced by the proxy provider API layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProxyApiError(pub String);

impl std::fmt::Display for ProxyApiError {
    /// Formats the error message verbatim.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ProxyApiError {}

/// Provider-specific URL defaults and status codes for one proxy vendor.
#[derive(Debug, Clone, Copy)]
pub struct ProxyApiProfile {
    pub name: &'static str,
    pub host_keywords: &'static [&'static str],
    pub count_keys: &'static [&'static str],
    pub format_defaults: &'static [(&'static str, &'static str)],
    pub protocol_defaults: &'static [(&'static str, &'static [(&'static str, &'static str)])],
    pub success_codes: &'static [&'static str],
    pub fill_missing_params: bool,
}

const COMMON_COUNT_KEYS: &[&str] = &["count", "num", "cnt", "getnum"];
const COMMON_FORMAT_DEFAULTS: &[(&str, &str)] = &[
    ("format", "json"),
    ("type", "2"),
    ("wt", "json"),
    ("result_type", "json"),
    ("datatype", "json"),
];
const COMMON_PROTOCOL_DEFAULTS: &[(&str, &[(&str, &str)])] =
    &[("protocol", &[("http", "http"), ("socks5", "socks5")])];

const DEFAULT_SUCCESS_CODES: &[&str] = &["0", "1", "200", "10000", "success", "ok"];

const PROFILES: &[ProxyApiProfile] = &[
    ProxyApiProfile {
        name: "youdaili",
        host_keywords: &["youdaili.com"],
        count_keys: &["count"],
        format_defaults: &[("format", "json")],
        protocol_defaults: COMMON_PROTOCOL_DEFAULTS,
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "kuaidaili",
        host_keywords: &["kdlapi.com", "kuaidaili.com"],
        count_keys: &["num"],
        format_defaults: &[("format", "json")],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "zhima",
        host_keywords: &["zhimacangku.com", "zhimahttp.com", "zmhttp.com"],
        count_keys: &["num"],
        format_defaults: &[("type", "2")],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "xiaoxiang",
        host_keywords: &["xiaoxiangdaili.com"],
        count_keys: &["cnt"],
        format_defaults: &[("wt", "json")],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "xiequ",
        host_keywords: &["xiequ.cn"],
        count_keys: &["num"],
        format_defaults: &[("type", "2")],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "juliang",
        host_keywords: &["juliangip.com"],
        count_keys: &["num"],
        format_defaults: &[("result_type", "json")],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "qingguo",
        host_keywords: &["qg.net", "qingguo", "qingguodaili"],
        count_keys: &["num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "yiniuyun",
        host_keywords: &["16yun.cn", "yiniuyun"],
        count_keys: &["num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "pinyi",
        host_keywords: &["pyhttp", "pinyi", "taolop.com"],
        count_keys: &["count", "num"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "taiyang",
        host_keywords: &["taiyang", "taiyangdaili"],
        count_keys: &["num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "mogu",
        host_keywords: &["mogu", "mogumiao"],
        count_keys: &["num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "xundaili",
        host_keywords: &["xundaili"],
        count_keys: &["num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "zdaye",
        host_keywords: &["zdaye.com"],
        count_keys: &["count", "num"],
        format_defaults: &[("returnType", "2")],
        protocol_defaults: &[],
        success_codes: &["10001"],
        fill_missing_params: true,
    },
    ProxyApiProfile {
        name: "duomi",
        host_keywords: &["duomi", "duoip"],
        count_keys: &["getnum", "num", "count"],
        format_defaults: &[],
        protocol_defaults: &[],
        success_codes: DEFAULT_SUCCESS_CODES,
        fill_missing_params: true,
    },
];

const GENERIC_PROFILE: ProxyApiProfile = ProxyApiProfile {
    name: "generic",
    host_keywords: &[],
    count_keys: COMMON_COUNT_KEYS,
    format_defaults: COMMON_FORMAT_DEFAULTS,
    protocol_defaults: COMMON_PROTOCOL_DEFAULTS,
    success_codes: DEFAULT_SUCCESS_CODES,
    fill_missing_params: false,
};

const SUCCESS_CODES: &[&str] = &["0", "1", "200", "10000", "success", "ok", "true", "none", ""];
const CODE_KEYS: &[&str] = &[
    "code",
    "errno",
    "errorcode",
    "error_code",
    "status",
    "status_code",
    "ret",
];
const SUCCESS_KEYS: &[&str] = &["success", "ok"];
const MESSAGE_KEYS: &[&str] = &[
    "msg", "message", "errmsg", "errormsg", "error_msg", "error", "reason", "desc",
];
const PROXY_VALUE_KEYS: &[&str] = &[
    "proxy",
    "addr",
    "address",
    "ipport",
    "ip_port",
    "server",
    "proxyip",
    "proxy_ip",
    "ip_port_str",
];
const HOST_KEYS: &[&str] = &["ip", "host", "hostname", "proxy_ip", "proxyip"];
const PORT_KEYS: &[&str] = &["port", "proxy_port", "proxyport"];
const USERNAME_KEYS: &[&str] = &[
    "username",
    "user",
    "account",
    "authkey",
    "auth_key",
    "userid",
    "user_name",
];
const PASSWORD_KEYS: &[&str] = &["password", "pass", "pwd", "authpwd", "auth_pwd", "passwd"];
const SCHEME_KEYS: &[&str] = &["protocol", "scheme", "proxy_type", "proxytype", "httptype"];
const TTL_KEYS: &[&str] = &[
    "ttl",
    "life",
    "lifetime",
    "survival",
    "expire",
    "expires",
    "expired",
    "expire_time",
    "expiretime",
    "deadline",
    "valid_time",
    "validtime",
];
const SENSITIVE_QUERY_KEYS: &[&str] = &[
    "appkey",
    "app_key",
    "appsecret",
    "app_secret",
    "auth",
    "authkey",
    "authpwd",
    "key",
    "pack",
    "password",
    "passwd",
    "pwd",
    "secret",
    "secret_id",
    "sign",
    "signature",
    "token",
    "trade_no",
    "uid",
    "user",
    "username",
    "vkey",
];

/// Normalizes the protocol choice accepted by the API provider.
pub fn normalize_proxy_api_protocol(protocol: Option<&str>) -> String {
    let text = protocol.unwrap_or("http").trim().to_lowercase();
    if text == "auto" {
        return "auto".to_string();
    }
    if text == "socks" || text == "socks5" {
        return "socks5".to_string();
    }
    "http".to_string()
}

/// Masks sensitive query values in a provider API URL for safe display.
pub fn mask_proxy_api_url(api_url: &str) -> String {
    let target = api_url.trim();
    if target.is_empty() {
        return String::new();
    }
    let (base, mut pairs, fragment) = split_url(target);
    for (key, value) in pairs.iter_mut() {
        if SENSITIVE_QUERY_KEYS.contains(&key.to_lowercase().as_str()) {
            *value = "***".to_string();
        }
    }
    join_url(&base, &pairs, &fragment, true)
}

/// Clamps the requested proxy count to at least one.
fn normalize_count(count: i64) -> i64 {
    count.max(1)
}

/// Detects the provider profile from the API URL's host and path.
pub fn detect_proxy_api_profile(api_url: &str) -> &'static ProxyApiProfile {
    let target = api_url.trim().to_lowercase();
    let haystack = match url::Url::parse(&target) {
        Ok(parsed) => {
            let host = parsed.host_str().unwrap_or_default().to_string();
            let netloc = match parsed.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            };
            format!("{}{}", netloc, parsed.path())
        }
        Err(_) => {
            let without_scheme = target
                .split_once("://")
                .map(|(_, rest)| rest)
                .unwrap_or(&target);
            let without_fragment = without_scheme
                .split_once('#')
                .map(|(rest, _)| rest)
                .unwrap_or(without_scheme);
            without_fragment
                .split_once('?')
                .map(|(rest, _)| rest)
                .unwrap_or(without_fragment)
                .to_string()
        }
    };
    for profile in PROFILES {
        if profile
            .host_keywords
            .iter()
            .any(|keyword| haystack.contains(&keyword.to_lowercase()))
        {
            return profile;
        }
    }
    &GENERIC_PROFILE
}

/// Fills blank values for the first matching query key; appends the first key
/// when allowed and absent.
fn fill_query_keys(
    query: &mut Vec<(String, String)>,
    keys: &[&str],
    value: &str,
    allow_missing: bool,
) -> bool {
    let lowered: Vec<String> = keys.iter().map(|k| k.to_lowercase()).collect();
    let mut found = false;
    for (key, current_value) in query.iter_mut() {
        if !lowered.contains(&key.to_lowercase()) {
            continue;
        }
        found = true;
        if current_value.trim().is_empty() {
            *current_value = value.to_string();
            return true;
        }
        break;
    }
    if allow_missing && !found {
        if let Some(first) = keys.first() {
            query.push(((*first).to_string(), value.to_string()));
            return true;
        }
    }
    false
}

/// Fills the first blank format default or appends the first default when no
/// listed key exists yet.
fn fill_query_defaults(
    query: &mut Vec<(String, String)>,
    defaults: &[(&str, &str)],
    allow_missing: bool,
) -> bool {
    if defaults.is_empty() {
        return false;
    }
    let mut matched_existing_key = false;
    for (default_key, default_value) in defaults {
        for (key, current_value) in query.iter_mut() {
            if !key.eq_ignore_ascii_case(default_key) {
                continue;
            }
            matched_existing_key = true;
            if current_value.trim().is_empty() {
                *current_value = (*default_value).to_string();
                return true;
            }
            break;
        }
    }
    if allow_missing && !matched_existing_key {
        let (key, value) = defaults[0];
        query.push((key.to_string(), value.to_string()));
        return true;
    }
    false
}

/// Fills the protocol mapping default into a query parameter.
fn fill_protocol_defaults(
    query: &mut Vec<(String, String)>,
    defaults: &[(&str, &[(&str, &str)])],
    protocol: &str,
    allow_missing: bool,
) -> bool {
    if defaults.is_empty() {
        return false;
    }
    let normalized = normalize_proxy_api_protocol(Some(protocol));
    let mut matched_existing_key = false;
    for (key, mapping_items) in defaults {
        let value = mapping_items
            .iter()
            .find(|(from, _)| *from == normalized)
            .map(|(_, to)| *to);
        let Some(value) = value else { continue };
        for (current_key, current_value) in query.iter_mut() {
            if !current_key.eq_ignore_ascii_case(key) {
                continue;
            }
            matched_existing_key = true;
            if current_value.trim().is_empty() {
                *current_value = value.to_string();
                return true;
            }
            break;
        }
    }
    if allow_missing && !matched_existing_key {
        let (key, mapping_items) = defaults[0];
        if let Some(value) = mapping_items
            .iter()
            .find(|(from, _)| *from == normalized)
            .map(|(_, to)| *to)
        {
            query.push((key.to_string(), value.to_string()));
            return true;
        }
    }
    false
}

/// Splits a URL into its base, ordered decoded query pairs and fragment.
fn split_url(url: &str) -> (String, Vec<(String, String)>, String) {
    let (before_fragment, fragment) = match url.split_once('#') {
        Some((a, b)) => (a.to_string(), b.to_string()),
        None => (url.to_string(), String::new()),
    };
    match before_fragment.split_once('?') {
        Some((base, query)) => {
            let mut pairs = Vec::new();
            for piece in query.split('&') {
                if piece.is_empty() {
                    continue;
                }
                let plus_decoded = piece.replace('+', " ");
                let decoded = percent_encoding::percent_decode_str(&plus_decoded)
                    .decode_utf8_lossy()
                    .into_owned();
                match decoded.split_once('=') {
                    Some((k, v)) => pairs.push((k.to_string(), v.to_string())),
                    None => pairs.push((decoded, String::new())),
                }
            }
            (base.to_string(), pairs, fragment)
        }
        None => (before_fragment, Vec::new(), fragment),
    }
}

/// Form-url-encodes a component like Python's `urlencode` (`*` kept only when
/// `safe_star` is true).
fn form_encode(value: &str, safe_star: bool) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char);
            }
            b' ' => out.push('+'),
            b'*' if safe_star => out.push('*'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Rebuilds a URL from its base, query pairs and fragment.
fn join_url(base: &str, pairs: &[(String, String)], fragment: &str, safe_star: bool) -> String {
    let mut out = base.to_string();
    if !pairs.is_empty() {
        out.push('?');
        let encoded: Vec<String> = pairs
            .iter()
            .map(|(k, v)| {
                format!(
                    "{}={}",
                    form_encode(k, safe_star),
                    form_encode(v, safe_star)
                )
            })
            .collect();
        out.push_str(&encoded.join("&"));
    }
    if !fragment.is_empty() {
        out.push('#');
        out.push_str(fragment);
    }
    out
}

/// A built provider API request URL paired with its detected profile.
#[derive(Debug, Clone)]
pub struct ProxyApiRequest {
    pub url: String,
    pub profile: &'static ProxyApiProfile,
}

/// Builds the provider API request URL with provider-specific defaults filled
/// into missing or blank query parameters.
pub fn build_proxy_api_request(
    api_url: &str,
    count: i64,
    protocol: &str,
) -> Result<ProxyApiRequest, ProxyApiError> {
    let target = api_url.trim();
    if target.is_empty() {
        return Err(ProxyApiError("请先填写代理 API 地址".to_string()));
    }
    let profile = detect_proxy_api_profile(target);
    let (base, mut query, fragment) = split_url(target);
    let allow_missing = profile.fill_missing_params;
    let count_value = normalize_count(count).to_string();

    let mut changed = fill_query_keys(
        &mut query,
        profile.count_keys,
        &count_value,
        allow_missing,
    );
    changed = fill_query_defaults(&mut query, profile.format_defaults, allow_missing) || changed;
    changed = fill_protocol_defaults(
        &mut query,
        profile.protocol_defaults,
        protocol,
        allow_missing,
    ) || changed;

    if !changed {
        return Ok(ProxyApiRequest {
            url: target.to_string(),
            profile,
        });
    }
    let url = join_url(&base, &query, &fragment, false);
    Ok(ProxyApiRequest { url, profile })
}

/// Convenience wrapper returning only the built URL.
pub fn build_proxy_api_url(
    api_url: &str,
    count: i64,
    protocol: &str,
) -> Result<String, ProxyApiError> {
    Ok(build_proxy_api_request(api_url, count, protocol)?.url)
}

/// Normalizes a scheme label using the fallback protocol when unknown.
fn normalize_proxy_scheme(scheme: Option<&str>, fallback_protocol: &str) -> String {
    let text = scheme.unwrap_or("").trim().to_lowercase();
    match text.as_str() {
        "socks" | "socks5" | "socks5h" => "socks5".to_string(),
        "socks4" => "socks4".to_string(),
        "http" => "http".to_string(),
        "https" => "https".to_string(),
        _ => {
            let fallback = normalize_proxy_api_protocol(Some(fallback_protocol));
            if fallback == "auto" {
                "http".to_string()
            } else {
                fallback
            }
        }
    }
}

/// Percent-encodes credentials with Python `quote(..., safe="")` semantics.
fn encode_credential(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// Formats normalized parts into a proxy URL string.
fn format_proxy_url(
    scheme: &str,
    host: &str,
    port: &str,
    username: &str,
    password: &str,
) -> String {
    let host = host.trim();
    let port = port.trim();
    let username = username.trim();
    let host = if host.contains(':') && !(host.starts_with('[') && host.ends_with(']')) {
        format!("[{host}]")
    } else {
        host.to_string()
    };
    if !username.is_empty() {
        let auth = encode_credential(username);
        let auth = if !password.is_empty() {
            format!("{auth}:{}", encode_credential(password))
        } else {
            auth
        };
        format!("{scheme}://{auth}@{host}:{port}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

/// Looks up a JSON object key: exact match first, then case-insensitive,
/// treating explicit `null` values as missing during the fallback pass.
fn get_any_key<'a>(item: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        if let Some(value) = item.get(*key) {
            return Some(value);
        }
    }
    for key in keys {
        let lowered = key.to_lowercase();
        if let Some((_, value)) = item
            .iter()
            .find(|(k, _)| k.to_lowercase() == lowered)
        {
            if !value.is_null() {
                return Some(value);
            }
        }
    }
    None
}

/// Checks that a port string is decimal and within 1..=65535.
fn is_valid_port(port: &str) -> bool {
    let trimmed = port.trim();
    !trimmed.is_empty()
        && trimmed.bytes().all(|b| b.is_ascii_digit())
        && trimmed
            .parse::<u32>()
            .map(|value| (1..=65535).contains(&value))
            .unwrap_or(false)
}

/// Converts a scalar JSON value into Python-like string text.
fn json_to_text(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => {
            if *b {
                "True".to_string()
            } else {
                "False".to_string()
            }
        }
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

/// Returns whether a JSON value is truthy following Python semantics.
fn is_truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|x| x != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// Extracts scheme, host, port, username and password from plain text.
fn parse_host_port_auth_text(
    text: &str,
    protocol: &str,
) -> Option<(String, String, String, String, String)> {
    let mut value = text.trim().trim_matches(|c| ['"', '\'', '<', '>'].contains(&c));
    if value.is_empty() {
        return None;
    }
    let mut scheme = normalize_proxy_scheme(None, protocol);
    if let Some(idx) = value.find("://") {
        let scheme_part = &value[..idx];
        let valid_scheme = !scheme_part.is_empty()
            && scheme_part
                .chars()
                .next()
                .map(|c| c.is_ascii_alphabetic())
                .unwrap_or(false)
            && scheme_part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
        if valid_scheme {
            scheme = normalize_proxy_scheme(Some(scheme_part), protocol);
            value = &value[idx + 3..];
        }
    }
    if let Some(idx) = value.find(['/', '?', '#']) {
        value = &value[..idx];
    }
    let mut username = String::new();
    let mut password = String::new();
    let mut host_port = value;
    if let Some((auth, rest)) = value.rsplit_once('@') {
        let (user, pass) = match auth.split_once(':') {
            Some((u, p)) => (u, p),
            None => (auth, ""),
        };
        username = percent_encoding::percent_decode_str(user)
            .decode_utf8_lossy()
            .trim()
            .to_string();
        password = percent_encoding::percent_decode_str(pass)
            .decode_utf8_lossy()
            .into_owned();
        host_port = rest;
    }
    if host_port.starts_with('[') {
        let static_re = OnceLock::new();
        let re: &Regex = static_re.get_or_init(|| {
            Regex::new(r"^\[([0-9A-Fa-f:.]+)]:(\d{1,5})(?::(.*))?$").unwrap()
        });
        if let Some(caps) = re.captures(host_port) {
            let host = caps.get(1).map(|m| m.as_str()).unwrap_or("").to_string();
            let port = caps.get(2).map(|m| m.as_str()).unwrap_or("").to_string();
            let extra = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let (extra_user, extra_pass) = match extra.split_once(':') {
                Some((u, p)) => (u.trim(), p),
                None => (extra.trim(), ""),
            };
            let final_user = if username.is_empty() {
                extra_user.trim().to_string()
            } else {
                username
            };
            let final_pass = if password.is_empty() {
                extra_pass.to_string()
            } else {
                password
            };
            return Some((scheme, host, port, final_user, final_pass));
        }
    }
    let parts: Vec<&str> = host_port.split(':').collect();
    if parts.len() >= 4 && is_valid_port(parts[1]) {
        let final_user = if username.is_empty() {
            parts[2].trim().to_string()
        } else {
            username
        };
        let final_pass = if password.is_empty() {
            parts[3..].join(":")
        } else {
            password
        };
        return Some((
            scheme,
            parts[0].trim().to_string(),
            parts[1].trim().to_string(),
            final_user,
            final_pass,
        ));
    }
    let (host, port) = host_port.rsplit_once(':')?;
    Some((
        scheme,
        host.trim().to_string(),
        port.trim().to_string(),
        username,
        password,
    ))
}

/// Parses a URL or bare proxy string into `(scheme, host, port, user, pass)`.
fn parse_proxy_string(
    text: &str,
    protocol: &str,
) -> Option<(String, String, String, String, String)> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(parsed) = url::Url::parse(trimmed) {
        if !parsed.scheme().is_empty() {
            if let Some(host) = parsed.host_str() {
                if let Some(port) = parsed.port() {
                    let host = host.trim_matches(|c| c == '[' || c == ']').to_string();
                    let username = percent_encoding::percent_decode_str(parsed.username())
                        .decode_utf8_lossy()
                        .trim()
                        .to_string();
                    let password = parsed
                        .password()
                        .map(|p| {
                            percent_encoding::percent_decode_str(p)
                                .decode_utf8_lossy()
                                .into_owned()
                        })
                        .unwrap_or_default();
                    return Some((
                        normalize_proxy_scheme(Some(parsed.scheme()), protocol),
                        host,
                        port.to_string(),
                        username,
                        password,
                    ));
                }
            }
        }
    }
    parse_host_port_auth_text(text, protocol)
}

/// Extracts proxy connection parts from a JSON object or string candidate.
fn extract_proxy_parts(
    item: &Value,
    protocol: &str,
) -> Option<(String, String, String, String, String)> {
    match item {
        Value::Object(obj) => {
            if let Some(proxy_value) = get_any_key(obj, PROXY_VALUE_KEYS) {
                if is_truthy(proxy_value) {
                    let text = json_to_text(proxy_value);
                    let (scheme, host, port, username, password) =
                        parse_proxy_string(&text, protocol)?;
                    if !username.is_empty() {
                        return Some((scheme, host, port, username, password));
                    }
                    let username = get_any_key(obj, USERNAME_KEYS)
                        .map(json_to_text)
                        .unwrap_or_default();
                    let password = get_any_key(obj, PASSWORD_KEYS)
                        .map(json_to_text)
                        .unwrap_or_default();
                    let scheme_value = get_any_key(obj, SCHEME_KEYS)
                        .filter(|v| is_truthy(v))
                        .map(json_to_text);
                    let final_scheme = normalize_proxy_scheme(
                        scheme_value.as_deref().or(Some(scheme.as_str())),
                        protocol,
                    );
                    return Some((
                        final_scheme,
                        host,
                        port,
                        username.trim().to_string(),
                        password,
                    ));
                }
            }
            let host = get_any_key(obj, HOST_KEYS).filter(|v| !v.is_null())?;
            let port = get_any_key(obj, PORT_KEYS).filter(|v| !v.is_null())?;
            let username = get_any_key(obj, USERNAME_KEYS)
                .filter(|v| is_truthy(v))
                .map(json_to_text)
                .unwrap_or_default();
            let password = get_any_key(obj, PASSWORD_KEYS)
                .filter(|v| is_truthy(v))
                .map(json_to_text)
                .unwrap_or_default();
            let scheme_key = get_any_key(obj, SCHEME_KEYS)
                .filter(|v| is_truthy(v))
                .map(json_to_text);
            let scheme = normalize_proxy_scheme(scheme_key.as_deref(), protocol);
            let host = json_to_text(host)
                .trim()
                .trim_matches(|c| c == '[' || c == ']')
                .to_string();
            Some((
                scheme,
                host,
                json_to_text(port).trim().to_string(),
                username.trim().to_string(),
                password,
            ))
        }
        Value::String(s) => parse_proxy_string(s, protocol),
        other => parse_proxy_string(&json_to_text(other), protocol),
    }
}

/// Extracts TTL-like metadata fields from a provider item object.
fn extract_ttl_metadata(item: &Value) -> Map<String, Value> {
    let mut metadata = Map::new();
    let Value::Object(obj) = item else {
        return metadata;
    };
    for key in TTL_KEYS {
        if let Some(value) = get_any_key(obj, &[key]) {
            let empty = match value {
                Value::Null => true,
                Value::String(s) => s.is_empty(),
                _ => false,
            };
            if !empty {
                metadata.insert((*key).to_string(), value.clone());
            }
        }
    }
    metadata
}

/// Shared seen-set and output buffers while collecting proxies.
struct Collector {
    proxies: Vec<String>,
    seen: std::collections::HashSet<String>,
    records: Option<Vec<Value>>,
    protocol: String,
}

impl Collector {
    /// Adds a parsed proxy parts tuple to the deduplicated result.
    fn add(
        &mut self,
        parts: Option<(String, String, String, String, String)>,
        metadata: Option<&Map<String, Value>>,
    ) {
        let Some((scheme, host, port, username, password)) = parts else {
            return;
        };
        if host.is_empty() || !is_valid_port(&port) {
            return;
        }
        let proxy = format_proxy_url(&scheme, &host, &port, &username, &password);
        let key = proxy.to_lowercase();
        if !self.seen.insert(key) {
            return;
        }
        self.proxies.push(proxy.clone());
        if let Some(records) = self.records.as_mut() {
            let mut record = Map::new();
            record.insert("proxy".into(), Value::String(proxy));
            record.insert("host".into(), Value::String(host));
            record.insert("port".into(), Value::String(port));
            record.insert("scheme".into(), Value::String(scheme));
            if !username.is_empty() {
                record.insert("username".into(), Value::String(username));
            }
            if let Some(metadata) = metadata {
                for (k, v) in metadata {
                    record.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            records.push(Value::Object(record));
        }
    }
}

/// Converts a CSV header and row into a JSON object suitable for extraction.
fn csv_row_to_item(header: &[String], row: &[String]) -> Option<Value> {
    if header.is_empty() || row.len() < 2 {
        return None;
    }
    let lower_header: Vec<String> = header.iter().map(|c| c.trim().to_lowercase()).collect();
    if !lower_header
        .iter()
        .any(|c| c == "ip" || c == "host" || c == "hostname")
    {
        return None;
    }
    if !lower_header.iter().any(|c| c == "port" || c == "proxy_port") {
        return None;
    }
    let mut obj = Map::new();
    for index in 0..header.len().min(row.len()) {
        let key = header[index].trim();
        if !key.is_empty() {
            obj.insert(key.to_string(), Value::String(row[index].trim().to_string()));
        }
    }
    Some(Value::Object(obj))
}

/// Collects proxy candidates from free-form text (lines, CSV, URLs, regex).
fn collect_from_text(text: &str, collector: &mut Collector) {
    static URL_RE: OnceLock<Regex> = OnceLock::new();
    static PROXY_RE: OnceLock<Regex> = OnceLock::new();
    let url_re = URL_RE.get_or_init(|| Regex::new(r"[a-zA-Z][a-zA-Z0-9+.-]*://[^\s,;|]+").unwrap());
    let proxy_re = PROXY_RE.get_or_init(|| {
        let host_pattern = r"(?:\d{1,3}(?:\.\d{1,3}){3}|[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+|\[[0-9A-Fa-f:.]+\])";
        Regex::new(&format!(
            r#"(?:[^\s:@,;|]+(?::[^\s@,;|]*)?@)?{host_pattern}:\d{{2,5}}(?::[^\s,;|]+(?::[^\s,;|]+)?)?"#
        ))
        .unwrap()
    });
    let mut csv_header: Option<Vec<String>> = None;
    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if line.contains(',') {
            let columns: Vec<String> = line.split(',').map(|p| p.trim().to_string()).collect();
            if let Some(header) = csv_header.as_ref() {
                let parts = csv_row_to_item(header, &columns)
                    .and_then(|item| extract_proxy_parts(&item, &collector.protocol));
                collector.add(parts, None);
                continue;
            }
            let lower_columns: Vec<String> =
                columns.iter().map(|c| c.to_lowercase()).collect();
            if lower_columns
                .iter()
                .any(|c| c == "ip" || c == "host" || c == "hostname")
            {
                csv_header = Some(columns);
                continue;
            }
            if columns.len() >= 4 && is_valid_port(&columns[1]) {
                let item = serde_json::json!({
                    "ip": columns[0],
                    "port": columns[1],
                    "username": columns[2],
                    "password": columns[3],
                });
                let parts = extract_proxy_parts(&item, &collector.protocol);
                collector.add(parts, None);
            }
        }
        let url_spans: Vec<(usize, usize)> =
            url_re.find_iter(line).map(|m| (m.start(), m.end())).collect();
        let mut candidates: Vec<String> =
            url_re.find_iter(line).map(|m| m.as_str().to_string()).collect();
        for m in proxy_re.find_iter(line) {
            let inside_url = url_spans
                .iter()
                .any(|(start, end)| *start <= m.start() && m.end() <= *end);
            if !inside_url {
                candidates.push(m.as_str().to_string());
            }
        }
        if candidates.is_empty() {
            candidates.push(line.to_string());
        }
        for candidate in candidates {
            let parts = parse_proxy_string(&candidate, &collector.protocol);
            collector.add(parts, None);
        }
    }
}

/// Recursively walks a JSON payload (bounded to depth 8) collecting proxies.
fn collect_from_payload(payload: &Value, collector: &mut Collector, depth: usize) {
    if depth > 8 {
        return;
    }
    match payload {
        Value::Object(obj) => {
            let parts = extract_proxy_parts(payload, &collector.protocol);
            let metadata = extract_ttl_metadata(payload);
            let has_parts = parts.is_some();
            collector.add(parts, Some(&metadata));
            for value in obj.values() {
                if has_parts && !value.is_object() && !value.is_array() {
                    continue;
                }
                collect_from_payload(value, collector, depth + 1);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_from_payload(item, collector, depth + 1);
            }
        }
        Value::String(s) => collect_from_text(s, collector),
        _ => {}
    }
}

/// Builds a human-readable message from a failed provider payload.
fn message_from_payload(payload: &Map<String, Value>) -> String {
    if let Some(message) = get_any_key(payload, MESSAGE_KEYS) {
        let text = json_to_text(message);
        if message != &Value::Null && !text.is_empty() {
            return text;
        }
    }
    Value::Object(payload.clone()).to_string()
}

/// Validates provider status fields and converts failures into errors.
fn raise_if_provider_failure(payload: &Value, profile: &ProxyApiProfile) -> Result<(), ProxyApiError> {
    let Value::Object(obj) = payload else {
        return Ok(());
    };
    if let Some(success_value) = get_any_key(obj, SUCCESS_KEYS) {
        let is_false = success_value == &Value::Bool(false)
            || json_to_text(success_value).trim().to_lowercase() == "false";
        if is_false {
            return Err(ProxyApiError(format!(
                "代理 API 返回失败: {}",
                message_from_payload(obj)
            )));
        }
    }
    let mut code_value: Option<&Value> = None;
    for key in CODE_KEYS {
        if let Some(value) = get_any_key(obj, &[key]) {
            if !value.is_null() {
                code_value = Some(value);
                break;
            }
        }
    }
    let Some(code_value) = code_value else {
        return Ok(());
    };
    let code_text = json_to_text(code_value).trim().to_lowercase();
    let profile_success = profile
        .success_codes
        .iter()
        .any(|code| code.trim().to_lowercase() == code_text);
    if !SUCCESS_CODES.contains(&code_text.as_str()) && !profile_success {
        return Err(ProxyApiError(format!(
            "代理 API 返回失败: {}",
            message_from_payload(obj)
        )));
    }
    Ok(())
}

/// Coerces an optional profile name into a known profile or the generic one.
fn coerce_profile(profile: Option<&str>) -> &'static ProxyApiProfile {
    if let Some(name) = profile {
        for candidate in PROFILES {
            if candidate.name == name {
                return candidate;
            }
        }
    }
    &GENERIC_PROFILE
}

/// Parses a JSON payload into deduplicated proxy URLs and detailed records.
fn parse_proxy_payload(
    payload: &Value,
    protocol: &str,
    profile: Option<&str>,
) -> Result<(Vec<String>, Vec<Value>), ProxyApiError> {
    let profile_obj = coerce_profile(profile);
    raise_if_provider_failure(payload, profile_obj)?;
    let mut collector = Collector {
        proxies: Vec::new(),
        seen: std::collections::HashSet::new(),
        records: Some(Vec::new()),
        protocol: normalize_proxy_api_protocol(Some(protocol)),
    };
    collect_from_payload(payload, &mut collector, 0);
    if collector.proxies.is_empty() {
        return Err(ProxyApiError(
            "代理 API 返回成功，但没有解析到代理 IP 和端口".to_string(),
        ));
    }
    let records = collector.records.unwrap_or_default();
    Ok((collector.proxies, records))
}

/// Parses a JSON provider payload into deduplicated proxy URLs.
pub fn parse_proxy_api_response(
    payload: &Value,
    protocol: &str,
    profile: Option<&str>,
) -> Result<Vec<String>, ProxyApiError> {
    parse_proxy_payload(payload, protocol, profile).map(|(proxies, _)| proxies)
}

/// Minimal XML tree node for provider XML payload conversion.
struct XmlNode {
    tag: String,
    text: String,
    children: Vec<XmlNode>,
}

/// Decodes the common XML entities in a text segment.
fn decode_xml_entities(input: &str) -> String {
    input
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// Parses a simple XML document into a node tree.
fn parse_xml(input: &str) -> Option<XmlNode> {
    let mut rest = input.trim().trim_start_matches('\u{feff}');
    loop {
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix("<?") {
            let end = stripped.find("?>")?;
            rest = &stripped[end + 2..];
        } else if let Some(stripped) = rest.strip_prefix("<!--") {
            let end = stripped.find("-->")?;
            rest = &stripped[end + 3..];
        } else if let Some(stripped) = rest.strip_prefix("<!") {
            let end = stripped.find('>')?;
            rest = &stripped[end + 1..];
        } else {
            break;
        }
    }
    let mut stack: Vec<XmlNode> = Vec::new();
    let mut root: Option<XmlNode> = None;
    while !rest.is_empty() {
        if let Some(stripped) = rest.strip_prefix("</") {
            let end = stripped.find('>')?;
            let tag = stripped[..end].trim().to_string();
            rest = &stripped[end + 1..];
            let node = stack.pop()?;
            if node.tag != tag {
                return None;
            }
            match stack.last_mut() {
                Some(parent) => parent.children.push(node),
                None => {
                    if root.is_some() {
                        return None;
                    }
                    root = Some(node);
                }
            }
        } else if let Some(stripped) = rest.strip_prefix('<') {
            let end = stripped.find('>')?;
            let raw_tag = stripped[..end].trim();
            rest = &stripped[end + 1..];
            let self_closing = raw_tag.ends_with('/');
            let name = raw_tag
                .split_whitespace()
                .next()
                .unwrap_or(raw_tag)
                .trim_end_matches('/')
                .to_string();
            let node = XmlNode {
                tag: name,
                text: String::new(),
                children: Vec::new(),
            };
            if self_closing {
                match stack.last_mut() {
                    Some(parent) => parent.children.push(node),
                    None => {
                        if root.is_some() {
                            return None;
                        }
                        root = Some(node);
                    }
                }
            } else {
                stack.push(node);
            }
        } else {
            let next = rest.find('<').unwrap_or(rest.len());
            let text = decode_xml_entities(rest[..next].trim());
            if let Some(parent) = stack.last_mut() {
                parent.text.push_str(&text);
            } else if !text.is_empty() {
                return None;
            }
            rest = &rest[next..];
        }
    }
    if !stack.is_empty() {
        return None;
    }
    root
}

/// Converts an XML node into the Python reference dict/list shape.
fn xml_element_to_value(element: &XmlNode) -> Value {
    if element.children.is_empty() {
        return Value::String(element.text.clone());
    }
    let mut grouped: Vec<(String, Vec<&XmlNode>)> = Vec::new();
    for child in &element.children {
        let key = child
            .tag
            .rsplit_once(':')
            .map(|(_, name)| name)
            .unwrap_or(&child.tag)
            .to_lowercase();
        match grouped.iter_mut().find(|(k, _)| *k == key) {
            Some((_, values)) => values.push(child),
            None => grouped.push((key, vec![child])),
        }
    }
    let mut result = Map::new();
    for (key, values) in grouped {
        let value = if values.len() == 1 {
            xml_element_to_value(values[0])
        } else {
            Value::Array(values.into_iter().map(xml_element_to_value).collect())
        };
        result.insert(key, value);
    }
    Value::Object(result)
}

/// Parses an XML response body into a JSON-like payload.
fn load_xml_payload(text: &str) -> Option<Value> {
    let raw = text.trim();
    if !raw.starts_with('<') {
        return None;
    }
    let root = parse_xml(raw)?;
    let key = root
        .tag
        .rsplit_once(':')
        .map(|(_, name)| name)
        .unwrap_or(&root.tag)
        .to_lowercase();
    let mut obj = Map::new();
    obj.insert(key, xml_element_to_value(&root));
    Some(Value::Object(obj))
}

/// Loads a response text as JSON, treating invalid JSON and `null` as absent.
fn load_json_payload(text: &str) -> Option<Value> {
    serde_json::from_str::<Value>(text).ok().filter(|v| !v.is_null())
}

/// Parses raw provider response text (JSON, XML or plain text) into proxies.
pub fn parse_proxy_api_response_text(
    text: &str,
    protocol: &str,
    profile: Option<&str>,
) -> Result<Vec<String>, ProxyApiError> {
    if let Some(payload) = load_json_payload(text) {
        return parse_proxy_api_response(&payload, protocol, profile);
    }
    if let Some(payload) = load_xml_payload(text) {
        return parse_proxy_api_response(&payload, protocol, profile);
    }
    let mut collector = Collector {
        proxies: Vec::new(),
        seen: std::collections::HashSet::new(),
        records: Some(Vec::new()),
        protocol: normalize_proxy_api_protocol(Some(protocol)),
    };
    collect_from_text(text, &mut collector);
    if collector.proxies.is_empty() {
        let first_line = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        if !first_line.is_empty() {
            let preview: String = first_line.chars().take(120).collect();
            return Err(ProxyApiError(format!(
                "代理 API 返回成功，但没有解析到代理 IP 和端口。原始返回: {preview}"
            )));
        }
        return Err(ProxyApiError(
            "代理 API 返回成功，但没有解析到代理 IP 和端口".to_string(),
        ));
    }
    Ok(collector.proxies)
}

/// Result of fetching and parsing a provider API response.
#[derive(Debug, Clone)]
pub struct ProxyApiResult {
    pub proxies: Vec<String>,
    pub response: Value,
    pub proxy_records: Vec<Value>,
}

/// Default blocking HTTP GET implementation used for provider API requests.
fn default_http_get(url: &str, timeout: Duration) -> Result<String, ProxyApiError> {
    let agent = ureq::AgentBuilder::new()
        .timeout(timeout)
        .user_agent("Mozilla/5.0 (biliTickerBuy)")
        .build();
    match agent.get(url).call() {
        Ok(response) => response
            .into_string()
            .map_err(|e| ProxyApiError(format!("读取代理 API 响应失败: {e}"))),
        Err(ureq::Error::Status(code, _)) => Err(ProxyApiError(format!(
            "代理 API 请求失败，HTTP 状态码: {code}"
        ))),
        Err(e) => Err(ProxyApiError(format!("代理 API 请求失败: {e}"))),
    }
}

/// Fetches a provider API response using an injected transport closure.
pub fn fetch_proxy_api_with<F>(
    api_url: &str,
    count: i64,
    protocol: &str,
    timeout: Option<Duration>,
    request: F,
) -> Result<ProxyApiResult, ProxyApiError>
where
    F: FnOnce(&str, Duration) -> Result<String, ProxyApiError>,
{
    let request_url = build_proxy_api_request(api_url, count, protocol)?;
    let timeout = timeout.unwrap_or(Duration::from_secs(15));
    let raw_text = request(&request_url.url, timeout)?;
    if let Some(payload) = load_json_payload(&raw_text) {
        let (proxies, records) = parse_proxy_payload(&payload, protocol, Some(request_url.profile.name))?;
        let response = if payload.is_object() {
            payload
        } else {
            serde_json::json!({ "data": payload })
        };
        return Ok(ProxyApiResult {
            proxies,
            response,
            proxy_records: records,
        });
    }
    if let Some(payload) = load_xml_payload(&raw_text) {
        let (proxies, records) = parse_proxy_payload(&payload, protocol, Some(request_url.profile.name))?;
        let response = if payload.is_object() {
            payload
        } else {
            serde_json::json!({ "data": payload })
        };
        return Ok(ProxyApiResult {
            proxies,
            response,
            proxy_records: records,
        });
    }
    let mut collector = Collector {
        proxies: Vec::new(),
        seen: std::collections::HashSet::new(),
        records: Some(Vec::new()),
        protocol: normalize_proxy_api_protocol(Some(protocol)),
    };
    collect_from_text(&raw_text, &mut collector);
    if collector.proxies.is_empty() {
        parse_proxy_api_response_text(&raw_text, protocol, Some(request_url.profile.name))?;
    }
    Ok(ProxyApiResult {
        proxies: collector.proxies,
        response: serde_json::json!({ "raw": raw_text }),
        proxy_records: collector.records.unwrap_or_default(),
    })
}

/// Fetches proxies from a provider API using the default HTTP transport.
pub fn fetch_proxy_api(
    api_url: &str,
    count: i64,
    protocol: &str,
    timeout: Option<Duration>,
) -> Result<ProxyApiResult, ProxyApiError> {
    fetch_proxy_api_with(api_url, count, protocol, timeout, default_http_get)
}
