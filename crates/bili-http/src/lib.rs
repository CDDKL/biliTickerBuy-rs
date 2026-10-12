//! Blocking HTTP client for Bilibili endpoints (port of `util/request/BiliRequest.py`).
//! All hosts are configurable via [`Endpoints`] so tests can point at a local mock.
use serde_json::Value;
use std::sync::RwLock;
use std::time::Duration;

pub const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";

/// Base URLs of every service the app talks to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Endpoints {
    /// `https://show.bilibili.com` (ticket APIs)
    pub show: String,
    /// `https://passport.bilibili.com` (QR login)
    pub passport: String,
    /// `https://api.bilibili.com` (nav / user info)
    pub api: String,
    /// `https://mall.bilibili.com` (mobile ticket page + page state)
    pub mall: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            show: "https://show.bilibili.com".into(),
            passport: "https://passport.bilibili.com".into(),
            api: "https://api.bilibili.com".into(),
            mall: "https://mall.bilibili.com".into(),
        }
    }
}

impl Endpoints {
    /// Point every service at one base URL (e.g. a local mock server).
    pub fn all(base: &str) -> Self {
        let b = base.trim_end_matches('/').to_string();
        Self {
            show: b.clone(),
            passport: b.clone(),
            api: b.clone(),
            mall: b,
        }
    }
    /// Read overrides from `BTB_SHOW_BASE`, `BTB_PASSPORT_BASE`, `BTB_API_BASE`, `BTB_MALL_BASE`.
    pub fn from_env() -> Self {
        let mut e = Self::default();
        let get = |k: &str| {
            std::env::var(k)
                .ok()
                .filter(|v| !v.trim().is_empty())
                .map(|v| v.trim_end_matches('/').to_string())
        };
        if let Some(v) = get("BTB_SHOW_BASE") {
            e.show = v;
        }
        if let Some(v) = get("BTB_PASSPORT_BASE") {
            e.passport = v;
        }
        if let Some(v) = get("BTB_API_BASE") {
            e.api = v;
        }
        if let Some(v) = get("BTB_MALL_BASE") {
            e.mall = v;
        }
        e
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    /// Port of `BiliRateLimitError`.
    #[error("请求被限流(HTTP 429)")]
    RateLimited(Response),
    #[error("响应不是 JSON (HTTP {status}): {snippet}")]
    NonJson { status: u16, snippet: String },
    #[error("HTTP {0}")]
    Status(u16),
    #[error("连接异常: {0}")]
    Transport(String),
}

pub type Result<T> = std::result::Result<T, HttpError>;

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }
    pub fn json(&self) -> Result<Value> {
        serde_json::from_str(&self.body).map_err(|_| HttpError::NonJson {
            status: self.status,
            snippet: self.body.chars().take(120).collect(),
        })
    }
    pub fn error_for_status(self) -> Result<Self> {
        if (200..300).contains(&self.status) {
            Ok(self)
        } else {
            Err(HttpError::Status(self.status))
        }
    }
}

pub struct BiliClient {
    agent: ureq::Agent,
    pub endpoints: Endpoints,
    cookie_header: RwLock<String>,
    user_agent: String,
}

impl BiliClient {
    pub fn new(endpoints: Endpoints) -> Self {
        Self::with_timeouts(
            endpoints,
            Duration::from_millis(3050),
            Duration::from_secs(8),
        )
    }
    pub fn with_timeouts(endpoints: Endpoints, connect: Duration, read: Duration) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(connect)
            .timeout_read(read)
            .redirects(0)
            .build();
        Self {
            agent,
            endpoints,
            cookie_header: RwLock::new(String::new()),
            user_agent: DESKTOP_UA.into(),
        }
    }
    pub fn set_cookie_header(&self, h: impl Into<String>) {
        *self.cookie_header.write().unwrap() = h.into();
    }
    pub fn cookie_header(&self) -> String {
        self.cookie_header.read().unwrap().clone()
    }
    pub fn set_user_agent(&mut self, ua: impl Into<String>) {
        self.user_agent = ua.into();
    }

    fn req(&self, method: &str, url: &str, headers: &[(&str, &str)]) -> ureq::Request {
        let mut r = self
            .agent
            .request(method, url)
            .set("user-agent", &self.user_agent)
            .set("accept", "*/*")
            .set("accept-language", "zh-CN,zh;q=0.9");
        let cookie = self.cookie_header();
        if !cookie.is_empty() {
            r = r.set("cookie", &cookie);
        }
        for (k, v) in headers {
            r = r.set(k, v);
        }
        r
    }

    fn finish(res: std::result::Result<ureq::Response, ureq::Error>) -> Result<Response> {
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(t)) => return Err(HttpError::Transport(t.to_string())),
        };
        let status = resp.status();
        let mut headers = Vec::new();
        let mut names = resp.headers_names();
        names.dedup(); // ureq lists a repeated header (e.g. Set-Cookie) once per occurrence
        for name in names {
            for v in resp.all(&name) {
                headers.push((name.clone(), v.to_string()));
            }
        }
        let body = resp
            .into_string()
            .map_err(|e| HttpError::Transport(e.to_string()))?;
        let r = Response {
            status,
            headers,
            body,
        };
        if status == 429 {
            return Err(HttpError::RateLimited(r));
        }
        Ok(r)
    }

    pub fn get(&self, url: &str) -> Result<Response> {
        self.get_with(url, &[])
    }
    pub fn get_with(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response> {
        Self::finish(self.req("GET", url, headers).call())
    }
    pub fn post_json(&self, url: &str, body: &Value) -> Result<Response> {
        self.post_json_with(url, body, &[])
    }
    pub fn post_json_with(
        &self,
        url: &str,
        body: &Value,
        headers: &[(&str, &str)],
    ) -> Result<Response> {
        Self::finish(
            self.req("POST", url, headers)
                .set("content-type", "application/json")
                .send_string(&body.to_string()),
        )
    }
    /// POST a raw body (e.g. ntfy plain text).
    pub fn post_body_with(
        &self,
        url: &str,
        body: &str,
        headers: &[(&str, &str)],
    ) -> Result<Response> {
        Self::finish(self.req("POST", url, headers).send_string(body))
    }
    /// GET and decode JSON.
    pub fn get_json(&self, url: &str) -> Result<Value> {
        self.get(url)?.json()
    }
}

/// Bilibili responses carry the result code as `errno` or `code`.
pub fn errno(v: &Value) -> Option<i64> {
    v.get("errno")
        .or_else(|| v.get("code"))
        .and_then(|c| c.as_i64().or_else(|| c.as_str()?.parse().ok()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn errno_prefers_errno_then_code() {
        assert_eq!(errno(&serde_json::json!({"errno": 3, "code": 0})), Some(3));
        assert_eq!(errno(&serde_json::json!({"code": "100001"})), Some(100001));
        assert_eq!(errno(&serde_json::json!({})), None);
    }
    #[test]
    fn endpoints_all_strips_slash() {
        assert_eq!(
            Endpoints::all("http://127.0.0.1:1/").show,
            "http://127.0.0.1:1"
        );
        assert_eq!(Endpoints::default().show, "https://show.bilibili.com");
    }
}
