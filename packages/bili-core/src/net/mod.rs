//! Network layer: blocking HTTP client, H2/JA3 transport, proxy pool/Clash
//! helpers, clock sync and 会员购 error codes.
//!
//! All hosts are configurable via [`Endpoints`] so tests can point at a local mock.
mod h2;
pub mod api;
pub mod backoff;
pub mod clash;
pub mod error_codes;
pub mod ja3;
pub mod manager;
pub mod state;
pub mod tester;
pub mod time;

pub use api::{
    build_proxy_api_request, build_proxy_api_url, detect_proxy_api_profile, fetch_proxy_api,
    fetch_proxy_api_with, mask_proxy_api_url, normalize_proxy_api_protocol,
    parse_proxy_api_response, parse_proxy_api_response_text, ProxyApiError, ProxyApiProfile,
    ProxyApiRequest, ProxyApiResult,
};
pub use backoff::ProxyBackoff;
pub use clash::{ClashError, ClashManager, DEFAULT_MAX_CLASH_PROXY_PORTS};
pub use error_codes::ErrorCodes;
pub use h2::{
    default_ja3_h2_factory, local_fanout_h2_factory, normalize_fanout_sources, AbstractH2Client,
    FanoutH2Client, H2ClientConfig, H2ClientFactory, H2Error, H2ErrorKind, H2Response, Ja3H2Client,
    SourceAddress, UreqH2Client,
};
pub use h2::transport::{
    default_factory as default_h2_connection_factory, DefaultH2Connection, H2Connection,
    H2ConnectionConfig, H2ConnectionFactory,
};
pub use manager::{build_task_proxy_list, ProxyManager};
pub use state::{ProxyStateEntry, ProxyStateRegistry};
pub use tester::{test_proxy_connectivity, ProxyTestResult, ProxyTester};
pub use time::*;

use serde_json::Value;
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

pub const DESKTOP_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36";
pub const H2CLIENT_CONNECTIONS_PER_SOURCE_IP: usize = 3;
pub const H2CLIENT_HEALTHCHECK_URL: &str = "https://show.bilibili.com/";
pub const H2CLIENT_HEALTHCHECK_HOST: &str = "show.bilibili.com";
pub const H2CLIENT_HEALTHCHECK_TIMEOUT: f64 = 2.0;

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
    /// Returns the production Bilibili service base URLs.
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
    /// Port of `BiliConnectionError` (timeout / HTTP/2 local protocol recovery exhausted).
    #[error("{0}")]
    Connection(String),
}

pub type Result<T> = std::result::Result<T, HttpError>;

#[derive(Debug, Clone)]
pub struct Response {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Response {
    /// Returns the first header value matching `name` case-insensitively.
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
    /// Returns every header value matching `name` case-insensitively.
    pub fn headers_all(&self, name: &str) -> Vec<&str> {
        self.headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect()
    }
    /// Parses the response body as JSON.
    pub fn json(&self) -> Result<Value> {
        serde_json::from_str(&self.body).map_err(|_| HttpError::NonJson {
            status: self.status,
            snippet: self.body.chars().take(120).collect(),
        })
    }
    /// Returns an error when the status code is outside the 2xx range.
    pub fn error_for_status(self) -> Result<Self> {
        if (200..300).contains(&self.status) {
            Ok(self)
        } else {
            Err(HttpError::Status(self.status))
        }
    }
}

/// Options for the custom HTTP/2 client pool (proxy fan-out etc.).
#[derive(Debug, Clone)]
pub struct H2ClientOptions {
    pub proxy_pool: Option<Vec<String>>,
    pub connections_per_source_ip: usize,
    pub healthcheck_url: String,
    pub healthcheck_host: String,
    pub timeout: Duration,
}

impl Default for H2ClientOptions {
    /// Uses production healthcheck defaults and 3 connections per source IP.
    fn default() -> Self {
        Self {
            proxy_pool: None,
            connections_per_source_ip: H2CLIENT_CONNECTIONS_PER_SOURCE_IP,
            healthcheck_url: H2CLIENT_HEALTHCHECK_URL.into(),
            healthcheck_host: H2CLIENT_HEALTHCHECK_HOST.into(),
            timeout: Duration::from_secs_f64(H2CLIENT_HEALTHCHECK_TIMEOUT),
        }
    }
}

/// Construction options for [`BiliClient`].
#[derive(Clone)]
pub struct BiliClientOptions {
    pub proxy: String,
    pub proxy_failure_threshold: u32,
    pub proxy_cooldown_seconds: f64,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub h2_client_factory: Option<H2ClientFactory>,
    pub h2_client_options: H2ClientOptions,
}

impl Default for BiliClientOptions {
    /// Uses direct connection and the default timeouts.
    fn default() -> Self {
        Self {
            proxy: "none".into(),
            proxy_failure_threshold: 2,
            proxy_cooldown_seconds: 180.0,
            connect_timeout: Duration::from_millis(3050),
            read_timeout: Duration::from_secs(8),
            h2_client_factory: None,
            h2_client_options: H2ClientOptions::default(),
        }
    }
}

/// Callback invoked when Bilibili returns errno `100001` (maintenance refresh).
pub type MaintenanceHandler = Arc<dyn Fn() + Send + Sync>;

/// Blocking HTTP request facade with proxy pool management and H2 recovery.
pub struct BiliClient {
    pub endpoints: Endpoints,
    connect_timeout: Duration,
    read_timeout: Duration,
    proxy_manager: Mutex<ProxyManager>,
    headers: RwLock<Vec<(String, String)>>,
    cookie_header: RwLock<String>,
    h2_factory: H2ClientFactory,
    h2_options: RwLock<H2ClientOptions>,
    h2_client: Mutex<Option<Arc<dyn AbstractH2Client>>>,
    handler_100001: Mutex<Option<MaintenanceHandler>>,
}

/// Returns the default timeout values used by [`BiliClient::new`].
fn default_timeouts() -> (Duration, Duration) {
    (Duration::from_millis(3050), Duration::from_secs(8))
}

impl BiliClient {
    /// Creates a direct client with the default timeouts.
    pub fn new(endpoints: Endpoints) -> Self {
        let (connect, read) = default_timeouts();
        Self::with_timeouts(endpoints, connect, read)
    }

    /// Creates a direct client with custom connect/read timeouts.
    pub fn with_timeouts(endpoints: Endpoints, connect: Duration, read: Duration) -> Self {
        let options = BiliClientOptions {
            connect_timeout: connect,
            read_timeout: read,
            ..Default::default()
        };
        Self::with_options(endpoints, options).expect("direct proxy manager is always valid")
    }

    /// Creates a client from full options (proxy pool, H2 factory, timeouts).
    pub fn with_options(endpoints: Endpoints, options: BiliClientOptions) -> Result<Self> {
        let proxy_manager = ProxyManager::new(
            &options.proxy,
            options.proxy_failure_threshold,
            options.proxy_cooldown_seconds,
        )
        .map_err(HttpError::Transport)?;
        let default_headers = vec![
            ("user-agent".into(), DESKTOP_UA.into()),
            ("accept".into(), "*/*".into()),
            ("accept-language".into(), "zh-CN,zh;q=0.9".into()),
            (
                "referer".into(),
                "https://show.bilibili.com/".into(),
            ),
            (
                "content-type".into(),
                "application/x-www-form-urlencoded".into(),
            ),
        ];
        let h2_factory: H2ClientFactory = options
            .h2_client_factory
            .unwrap_or_else(default_ja3_h2_factory);
        Ok(Self {
            endpoints,
            connect_timeout: options.connect_timeout,
            read_timeout: options.read_timeout,
            proxy_manager: Mutex::new(proxy_manager),
            headers: RwLock::new(default_headers),
            cookie_header: RwLock::new(String::new()),
            h2_factory,
            h2_options: RwLock::new(options.h2_client_options),
            h2_client: Mutex::new(None),
            handler_100001: Mutex::new(None),
        })
    }

    /// Sets the Cookie header string (used both by `ureq` and H2 clients).
    pub fn set_cookie_header(&self, h: impl Into<String>) {
        *self.cookie_header.write().unwrap() = h.into();
    }

    /// Returns the current Cookie header string.
    pub fn cookie_header(&self) -> String {
        self.cookie_header.read().unwrap().clone()
    }

    /// Updates the User-Agent in the mutable request header list.
    pub fn set_user_agent(&mut self, ua: impl Into<String>) {
        let ua = ua.into();
        self.set_header("user-agent", &ua);
    }

    /// Returns the current User-Agent header (or the desktop default).
    pub fn get_user_agent(&self) -> String {
        self.headers
            .read()
            .unwrap()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
            .map(|(_, v)| v.clone())
            .unwrap_or_else(|| DESKTOP_UA.into())
    }

    /// Adds or replaces a persistent request header (case-insensitive).
    pub fn set_header(&self, name: &str, value: &str) {
        let mut headers = self.headers.write().unwrap();
        let lower = name.to_ascii_lowercase();
        if let Some(e) = headers.iter_mut().find(|(k, _)| *k == lower) {
            e.1 = value.to_string();
        } else {
            headers.push((lower, value.to_string()));
        }
    }

    /// Removes a persistent request header by name.
    pub fn remove_header(&self, name: &str) {
        let lower = name.to_ascii_lowercase();
        self.headers.write().unwrap().retain(|(k, _)| *k != lower);
    }

    /// Returns a snapshot of the persistent request headers.
    pub fn request_headers_snapshot(&self) -> Vec<(String, String)> {
        self.headers.read().unwrap().clone()
    }

    /// Registers the callback invoked for errno `100001`.
    pub fn set_100001_handler(&self, handler: Option<MaintenanceHandler>) {
        *self.handler_100001.lock().unwrap() = handler;
    }

    /// Calls the registered maintenance handler when `err == 100001`.
    pub fn handle_100001(&self, err: i64) -> bool {
        if err != 100001 {
            return false;
        }
        let handler = self.handler_100001.lock().unwrap().clone();
        let Some(handler) = handler else {
            return false;
        };
        handler();
        true
    }

    /// Returns a snapshot of the current proxy index.
    pub fn snapshot_proxy_state(&self) -> usize {
        self.proxy_manager.lock().unwrap().snapshot()
    }

    /// Restores a previously captured proxy index and rebuilds the H2 client.
    pub fn restore_proxy_state(&self, state: usize) -> Result<()> {
        self.proxy_manager
            .lock()
            .unwrap()
            .restore(state)
            .map_err(HttpError::Transport)?;
        self.invalidate_h2_client();
        Ok(())
    }

    /// Manually rotates to the next available proxy.
    pub fn switch_proxy(&self) -> bool {
        let rotated = self.proxy_manager.lock().unwrap().rotate();
        if rotated {
            self.invalidate_h2_client();
        }
        rotated
    }

    /// Returns the masked current proxy display string.
    pub fn current_proxy_display(&self) -> String {
        self.proxy_manager.lock().unwrap().current_proxy_display()
    }

    /// Returns the compact current proxy status text.
    pub fn current_proxy_status(&self) -> String {
        self.proxy_manager.lock().unwrap().current_proxy_status()
    }

    /// Returns the full proxy pool status text.
    pub fn proxy_pool_status(&self) -> String {
        self.proxy_manager.lock().unwrap().proxy_pool_status()
    }

    /// Replaces the proxy pool from a comma-separated string and updates H2 options.
    pub fn replace_proxy_pool(&self, proxy_string: &str) -> Result<()> {
        let mut mgr = self.proxy_manager.lock().unwrap();
        mgr.replace_proxy_list(proxy_string)
            .map_err(HttpError::Transport)?;
        let list = mgr.proxy_list.clone();
        drop(mgr);
        {
            let mut opts = self.h2_options.write().unwrap();
            if opts.proxy_pool.is_some() {
                opts.proxy_pool = Some(list);
            }
        }
        self.invalidate_h2_client();
        Ok(())
    }

    /// Returns whether any proxy in the pool is currently available.
    pub fn has_available_proxy(&self) -> bool {
        self.proxy_manager.lock().unwrap().has_available_proxy()
    }

    /// Returns whether the current proxy is available.
    pub fn is_current_proxy_available(&self) -> bool {
        self.proxy_manager.lock().unwrap().is_current_proxy_available()
    }

    /// Ensures the current proxy is usable, rotating if needed.
    pub fn ensure_active_proxy(&self) -> bool {
        let ok = self.proxy_manager.lock().unwrap().ensure_current_available();
        if ok {
            self.invalidate_h2_client();
        }
        ok
    }

    /// Marks the current proxy as failed (returns true if it entered cooldown).
    pub fn mark_current_proxy_failure(&self, reason: &str) -> bool {
        let entered = self
            .proxy_manager
            .lock()
            .unwrap()
            .mark_current_failure(reason);
        if entered {
            self.invalidate_h2_client();
        }
        entered
    }

    /// Marks the current proxy as healthy.
    pub fn mark_current_proxy_success(&self) {
        self.proxy_manager
            .lock()
            .unwrap()
            .mark_current_success();
    }

    /// Builds the final H2 header list for a method/body mode plus extra overrides.
    fn build_h2_headers(
        &self,
        method: &str,
        is_json: bool,
        extra: &[(&str, &str)],
    ) -> Vec<(String, String)> {
        let mut map: Vec<(String, String)> = Vec::new();
        let mut set = |name: &str, value: &str| {
            let lower = name.to_ascii_lowercase();
            if let Some(e) = map.iter_mut().find(|(k, _)| *k == lower) {
                e.1 = value.to_string();
            } else {
                map.push((lower, value.to_string()));
            }
        };
        set("accept", "*/*");
        set("connection", "keep-alive");
        for (name, value) in self.headers.read().unwrap().iter() {
            set(name, value);
        }
        for (name, value) in extra {
            set(name, value);
        }
        if method.eq_ignore_ascii_case("POST") {
            let has_explicit = extra
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"));
            if !has_explicit {
                set(
                    "content-type",
                    if is_json {
                        "application/json"
                    } else {
                        "application/x-www-form-urlencoded"
                    },
                );
            }
        } else {
            let has_explicit = extra
                .iter()
                .any(|(k, _)| k.eq_ignore_ascii_case("content-type"));
            if !has_explicit {
                map.retain(|(k, _)| k != "content-type");
            }
        }
        map
    }

    /// Parses the current Cookie header into `(name, value)` pairs.
    fn cookie_pairs(&self) -> Vec<(String, String)> {
        self.cookie_header()
            .split(';')
            .filter_map(|item| {
                let (k, v) = item.trim().split_once('=')?;
                let k = k.trim();
                if k.is_empty() {
                    None
                } else {
                    Some((k.to_string(), v.trim().to_string()))
                }
            })
            .collect()
    }

    /// Returns the lazily-created H2 client, building it when absent.
    fn ensure_h2_client(&self) -> std::result::Result<Arc<dyn AbstractH2Client>, H2Error> {
        let mut guard = self.h2_client.lock().unwrap();
        if let Some(c) = guard.as_ref() {
            return Ok(c.clone());
        }
        let (proxy, options) = {
            let mgr = self.proxy_manager.lock().unwrap();
            let proxy = if mgr.current_proxy().eq_ignore_ascii_case("none") {
                None
            } else {
                Some(mgr.current_proxy().to_string())
            };
            (proxy, self.h2_options.read().unwrap().clone())
        };
        let initial_headers = self.build_h2_headers("get", false, &[]);
        let cfg = H2ClientConfig {
            http2: true,
            proxy,
            proxy_pool: options.proxy_pool.clone(),
            connections_per_source_ip: options.connections_per_source_ip,
            connect_timeout: self.connect_timeout,
            read_timeout: self.read_timeout,
            headers: initial_headers,
            cookies: self.cookie_pairs(),
            healthcheck_url: options.healthcheck_url.clone(),
            healthcheck_host: options.healthcheck_host.clone(),
        };
        let client = (self.h2_factory)(cfg)?;
        *guard = Some(client.clone());
        Ok(client)
    }

    /// Invalidates the current H2 client, closing it if present.
    pub fn invalidate_h2_client(&self) {
        let old = self.h2_client.lock().unwrap().take();
        if let Some(c) = old {
            c.close();
        }
    }

    /// Refreshes headers/cookies and sends a HEAD request to prewarm the connection.
    pub fn prewarm_h2_connection(&self, url: &str) {
        let Ok(client) = self.ensure_h2_client() else {
            return;
        };
        client.replace_headers(self.build_h2_headers("head", false, &[]));
        for (name, value) in self.cookie_pairs() {
            client.set_cookie(&name, &value, ".bilibili.com");
        }
        let _ = client.head(url);
    }

    /// Sends one request through the H2 abstraction, refreshing headers and cookies.
    fn h2_send_inner(
        &self,
        method: &str,
        url: &str,
        data: Option<&Value>,
        is_json: bool,
        extra: &[(&str, &str)],
    ) -> std::result::Result<H2Response, H2Error> {
        let client = self.ensure_h2_client()?;
        client.replace_headers(self.build_h2_headers(method, is_json, extra));
        for (name, value) in self.cookie_pairs() {
            client.set_cookie(&name, &value, ".bilibili.com");
        }
        let lower = method.to_ascii_lowercase();
        match lower.as_str() {
            "head" => client.head(url),
            "get" => client.get(url, data),
            "post" => {
                if is_json {
                    client.post(url, None, data)
                } else {
                    client.post(url, data, None)
                }
            }
            _ => Err(H2Error::connect(format!("unsupported method: {method}"))),
        }
    }

    /// Public test/utility entry point mirroring Python `_h2_send`.
    pub fn h2_send(
        &self,
        method: &str,
        url: &str,
        data: Option<&Value>,
        is_json: bool,
    ) -> Result<Response> {
        let resp = self
            .h2_send_inner(method, url, data, is_json, &[])
            .map_err(|e| HttpError::Transport(e.message))?;
        Self::response_from_h2(resp)
    }

    /// Port of `_send_with_h2_recovery`: retries once after timeout/local protocol error.
    fn send_with_h2_recovery(
        &self,
        method: &str,
        url: &str,
        data: Option<&Value>,
        is_json: bool,
        extra: &[(&str, &str)],
    ) -> std::result::Result<Response, HttpError> {
        for attempt in 0..2 {
            match self.h2_send_inner(method, url, data, is_json, extra) {
                Ok(resp) => return Self::response_from_h2(resp),
                Err(e) if e.is_timeout() => {
                    self.invalidate_h2_client();
                    if attempt >= 1 {
                        return Err(HttpError::Connection(
                            "网络请求超时：服务器响应过慢，请稍后重试".into(),
                        ));
                    }
                }
                Err(e) if e.is_local_protocol() => {
                    self.invalidate_h2_client();
                    if attempt >= 1 {
                        return Err(HttpError::Connection(
                            "网络连接异常：HTTP/2 连接已断开，重试后仍失败，请稍后再试".into(),
                        ));
                    }
                }
                Err(e) => return Err(HttpError::Transport(e.message)),
            }
        }
        Err(HttpError::Connection("网络请求失败".into()))
    }

    /// Converts an H2 response into the public `Response`/`HttpError` contract.
    fn response_from_h2(resp: H2Response) -> Result<Response> {
        let status = resp.status.unwrap_or(0);
        let body = resp.text();
        let r = Response {
            status,
            headers: resp.headers,
            body,
        };
        if status == 429 {
            return Err(HttpError::RateLimited(r));
        }
        Ok(r)
    }

    /// Executes a request through H2 recovery, handling 412/429/success accounting.
    fn request(
        &self,
        method: &str,
        url: &str,
        data: Option<&Value>,
        is_json: bool,
        extra: &[(&str, &str)],
    ) -> Result<Response> {
        let resp = self.send_with_h2_recovery(method, url, data, is_json, extra)?;
        if resp.status == 429 {
            return Err(HttpError::RateLimited(resp));
        }
        if resp.status != 412 {
            self.mark_current_proxy_success();
        }
        Ok(resp)
    }

    /// GET a URL with no extra headers.
    pub fn get(&self, url: &str) -> Result<Response> {
        self.get_with(url, &[])
    }

    /// GET a URL with extra headers merged over the persistent header list.
    pub fn get_with(&self, url: &str, headers: &[(&str, &str)]) -> Result<Response> {
        self.request("GET", url, None, false, headers)
    }

    /// POST a JSON body with no extra headers.
    pub fn post_json(&self, url: &str, body: &Value) -> Result<Response> {
        self.post_json_with(url, body, &[])
    }

    /// POST a JSON body with extra headers merged over the persistent header list.
    pub fn post_json_with(
        &self,
        url: &str,
        body: &Value,
        headers: &[(&str, &str)],
    ) -> Result<Response> {
        self.request("POST", url, Some(body), true, headers)
    }

    /// POST a raw body (e.g. ntfy plain text) using a one-shot ureq request.
    pub fn post_body_with(
        &self,
        url: &str,
        body: &str,
        headers: &[(&str, &str)],
    ) -> Result<Response> {
        let mut builder = ureq::AgentBuilder::new()
            .timeout_connect(self.connect_timeout)
            .timeout_read(self.read_timeout)
            .redirects(0);
        let proxy = {
            let mgr = self.proxy_manager.lock().unwrap();
            if mgr.current_proxy().eq_ignore_ascii_case("none") {
                None
            } else {
                Some(mgr.current_proxy().to_string())
            }
        };
        if let Some(proxy) = proxy {
            let p = ureq::Proxy::new(&proxy).map_err(|e| HttpError::Transport(e.to_string()))?;
            builder = builder.proxy(p);
        }
        let agent = builder.build();
        let mut req = agent
            .request("POST", url)
            .set("user-agent", &self.get_user_agent());
        let cookie = self.cookie_header();
        if !cookie.is_empty() {
            req = req.set("cookie", &cookie);
        }
        for (k, v) in headers {
            req = req.set(k, v);
        }
        let res = req.send_string(body);
        let resp = match res {
            Ok(r) => r,
            Err(ureq::Error::Status(_, r)) => r,
            Err(ureq::Error::Transport(t)) => return Err(HttpError::Transport(t.to_string())),
        };
        let status = resp.status();
        let mut headers = Vec::new();
        let mut names = resp.headers_names();
        names.dedup();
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
