//! Login / cookie / account handling (port of `util/request/CookieManager.py`,
//! `interface/auth.py`, `tab/settings.py` account helpers).
//!
//! Note: the Python app only supports QR-code and cookie import login; there is
//! no SMS login to port.
pub mod store;

use crate::net::{errno, BiliClient, HttpError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
pub use store::KvStore;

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

#[derive(Debug)]
pub enum AuthError {
    NotLoggedIn,
    Http(HttpError),
    Io(std::io::Error),
    Api(String),
}
impl std::fmt::Display for AuthError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AuthError::NotLoggedIn => write!(f, "当前未登录，请登录"),
            AuthError::Http(e) => write!(f, "{e}"),
            AuthError::Io(e) => write!(f, "{e}"),
            AuthError::Api(m) => write!(f, "{m}"),
        }
    }
}
impl std::error::Error for AuthError {}
impl From<HttpError> for AuthError {
    fn from(e: HttpError) -> Self {
        Self::Http(e)
    }
}
impl From<std::io::Error> for AuthError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

/// `cookies.json` manager (current cookie, phone, account list).
pub struct CookieManager {
    pub db: KvStore,
}

const COOKIE_KEY: &str = "cookie";
const PHONE_KEY: &str = "phone";
const ACCOUNTS_KEY: &str = "accounts";

impl CookieManager {
    pub fn new(db: KvStore) -> Self {
        Self { db }
    }

    pub fn get_cookies(&self, force: bool) -> Result<Vec<Cookie>, AuthError> {
        match self.db.get(COOKIE_KEY) {
            Some(v) => Ok(serde_json::from_value(v).unwrap_or_default()),
            None if force => Ok(vec![]),
            None => Err(AuthError::NotLoggedIn),
        }
    }
    pub fn have_cookies(&self) -> bool {
        self.db.contains(COOKIE_KEY)
    }
    pub fn set_cookies(&self, c: &[Cookie]) -> Result<(), AuthError> {
        Ok(self.db.insert(COOKIE_KEY, json!(c))?)
    }
    pub fn get_cookies_str(&self) -> Result<String, AuthError> {
        Ok(cookies_header(&self.get_cookies(false)?))
    }
    pub fn get_cookies_value(&self, name: &str) -> Option<String> {
        self.get_cookies(true)
            .ok()
            .and_then(|c| cookie_value(&c, name).map(String::from))
    }
    pub fn phone(&self) -> Option<String> {
        self.db
            .get(PHONE_KEY)
            .and_then(|v| v.as_str().map(String::from))
    }
    pub fn set_phone(&self, p: &str) -> Result<(), AuthError> {
        Ok(self.db.insert(PHONE_KEY, json!(p))?)
    }

    pub fn get_accounts(&self) -> Vec<Account> {
        self.db
            .get(ACCOUNTS_KEY)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }
    fn save_accounts(&self, a: &[Account]) -> Result<(), AuthError> {
        Ok(self.db.insert(ACCOUNTS_KEY, json!(a))?)
    }

    /// Fetch user info for `cookies` and upsert the account by uid.
    pub fn add_account(
        &self,
        client: &BiliClient,
        cookies: Vec<Cookie>,
    ) -> Result<Account, AuthError> {
        let info = fetch_user_info(client, &cookies)?;
        let account = Account { cookies, ..info };
        let mut list: Vec<Account> = self
            .get_accounts()
            .into_iter()
            .filter(|a| a.uid != account.uid)
            .collect();
        list.push(account.clone());
        self.save_accounts(&list)?;
        Ok(account)
    }
    pub fn remove_account(&self, uid: &str) -> Result<(), AuthError> {
        let list: Vec<Account> = self
            .get_accounts()
            .into_iter()
            .filter(|a| a.uid != uid)
            .collect();
        self.save_accounts(&list)
    }
    pub fn find_by_uid(&self, uid: &str) -> Option<Account> {
        self.get_accounts().into_iter().find(|a| a.uid == uid)
    }
    /// Make an account the active one (writes its cookies to the `cookie` key).
    pub fn switch_account(&self, uid: &str) -> Result<Account, AuthError> {
        let a = self
            .find_by_uid(uid)
            .ok_or_else(|| AuthError::Api(format!("账号 {uid} 不存在")))?;
        self.set_cookies(&a.cookies)?;
        Ok(a)
    }
}

/// `GET {api}/x/web-interface/nav` → account info (cookies left empty).
pub fn fetch_user_info(client: &BiliClient, cookies: &[Cookie]) -> Result<Account, AuthError> {
    let url = format!("{}/x/web-interface/nav", client.endpoints.api);
    let header = cookies_header(cookies);
    let v = client
        .get_with(
            &url,
            &[
                ("cookie", &header),
                ("referer", "https://show.bilibili.com/"),
            ],
        )?
        .error_for_status()?
        .json()?;
    let d = v.get("data").cloned().unwrap_or(Value::Null);
    let s = |k: &str| match d.get(k) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    };
    Ok(Account {
        uid: s("mid"),
        name: s("uname"),
        face: s("face"),
        cookies: vec![],
        level: d
            .pointer("/level_info/current_level")
            .and_then(Value::as_i64)
            .unwrap_or(0),
        is_vip: d.get("vipStatus").and_then(Value::as_i64) == Some(1),
        coins: d.get("money").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

/// Username or `"Not login"` (Python `get_request_name`).
pub fn fetch_username(client: &BiliClient, cookies: &[Cookie]) -> String {
    match fetch_user_info(client, cookies) {
        Ok(a) if !a.name.is_empty() => a.name,
        _ => "Not login".into(),
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct QrLogin {
    pub login_url: String,
    pub qrcode_key: String,
}

/// `GET {passport}/x/passport-login/web/qrcode/generate` with retries.
pub fn start_qr_login(
    client: &BiliClient,
    max_retry: usize,
    retry_interval: Duration,
) -> Result<QrLogin, AuthError> {
    let url = format!(
        "{}/x/passport-login/web/qrcode/generate",
        client.endpoints.passport
    );
    let mut last = "二维码生成失败".to_string();
    for _ in 0..max_retry.max(1) {
        match client.get_json(&url) {
            Ok(v) if errno(&v) == Some(0) => {
                return Ok(QrLogin {
                    login_url: v["data"]["url"].as_str().unwrap_or_default().into(),
                    qrcode_key: v["data"]["qrcode_key"].as_str().unwrap_or_default().into(),
                });
            }
            Ok(v) => last = v["message"].as_str().unwrap_or(&last).to_string(),
            Err(e) => last = e.to_string(),
        }
        std::thread::sleep(retry_interval);
    }
    Err(AuthError::Api(last))
}

#[derive(Debug, Clone, PartialEq)]
pub enum QrPollResult {
    Confirmed { cookies: Vec<Cookie> },
    Failed { code: i64, message: String },
    Timeout { message: String },
}

/// Poll `qrcode/poll` until confirmed (code 0), failed (e.g. 86038 expired) or timeout.
/// 86101 (未扫码) and 86090 (已扫码未确认) keep polling.
pub fn poll_qr_login(
    client: &BiliClient,
    qrcode_key: &str,
    timeout: Duration,
    poll_interval: Duration,
) -> Result<QrPollResult, AuthError> {
    if qrcode_key.is_empty() {
        return Err(AuthError::Api("qrcode_key is required".into()));
    }
    let url = format!(
        "{}/x/passport-login/web/qrcode/poll?qrcode_key={}",
        client.endpoints.passport, qrcode_key
    );
    let deadline = Instant::now() + timeout;
    let mut last = "等待扫码".to_string();
    while Instant::now() < deadline {
        let resp = client.get(&url)?;
        let v = resp.json()?;
        if errno(&v) != Some(0) {
            last = v["message"].as_str().unwrap_or("轮询登录失败").into();
            std::thread::sleep(poll_interval);
            continue;
        }
        let code = v["data"]["code"].as_i64().unwrap_or(-1);
        if let Some(m) = v["data"]["message"].as_str() {
            last = m.into();
        }
        match code {
            0 => {
                let joined = resp.headers_all("set-cookie").join(",");
                return Ok(QrPollResult::Confirmed {
                    cookies: parse_cookie_list(&joined),
                });
            }
            86101 | 86090 => std::thread::sleep(poll_interval),
            _ => {
                return Ok(QrPollResult::Failed {
                    code,
                    message: last,
                })
            }
        }
    }
    Ok(QrPollResult::Timeout { message: last })
}

/// Choice strings look like `"10001 - alpha (Lv6)"`.
pub fn find_uid_from_choice(choice: &str) -> Option<&str> {
    choice
        .split(" - ")
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

pub fn resolve_default_account_choice<'a>(
    choices: &'a [String],
    active_uid: Option<&str>,
) -> Option<&'a String> {
    if let Some(uid) = active_uid {
        if let Some(c) = choices
            .iter()
            .find(|c| find_uid_from_choice(c) == Some(uid))
        {
            return Some(c);
        }
    }
    choices.first()
}

pub fn account_choice(a: &Account) -> String {
    format!("{} - {} (Lv{})", a.uid, a.name, a.level)
}
