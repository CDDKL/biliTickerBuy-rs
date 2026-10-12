//! Login / cookie / account handling (port of `util/request/CookieManager.py`).
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cookie {
    pub name: String,
    pub value: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Account {
    pub uid: String,
    pub name: String,
    pub face: String,
    pub cookies: Vec<Cookie>,
    #[serde(default)]
    pub level: i64,
    #[serde(default)]
    pub is_vip: bool,
    #[serde(default)]
    pub coins: f64,
}

/// Parse a `Set-Cookie`-style comma-joined header string into name/value pairs.
/// Commas inside attributes (e.g. `Expires=Wed, 21 Oct`) are re-merged.
pub fn parse_cookie_list(cookie_str: &str) -> Vec<Cookie> {
    let mut merged: Vec<String> = Vec::new();
    let mut current = String::new();
    for part in cookie_str.split(',') {
        if part.split(';').next().unwrap_or("").contains('=') {
            if !current.is_empty() {
                merged.push(current.trim().to_string());
            }
            current = part.to_string();
        } else {
            current.push(',');
            current.push_str(part);
        }
    }
    if !current.is_empty() {
        merged.push(current.trim().to_string());
    }
    merged
        .iter()
        .filter_map(|item| {
            let kv = item.split(';').next().unwrap_or("");
            kv.split_once('=').map(|(k, v)| Cookie {
                name: k.trim().into(),
                value: v.trim().into(),
            })
        })
        .collect()
}

/// Render cookies as a `Cookie:` request header value.
pub fn cookies_header(cookies: &[Cookie]) -> String {
    cookies
        .iter()
        .map(|c| format!("{}={}", c.name, c.value))
        .collect::<Vec<_>>()
        .join("; ")
}

pub fn cookie_value<'a>(cookies: &'a [Cookie], name: &str) -> Option<&'a str> {
    cookies
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.value.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_set_cookie_with_expires_commas() {
        let s = "SESSDATA=abc; Path=/; Expires=Wed, 21 Oct 2026 07:28:00 GMT,bili_jct=xyz; Path=/";
        let c = parse_cookie_list(s);
        assert_eq!(c.len(), 2);
        assert_eq!(cookie_value(&c, "bili_jct"), Some("xyz"));
        assert_eq!(cookies_header(&c), "SESSDATA=abc; bili_jct=xyz");
    }
}
