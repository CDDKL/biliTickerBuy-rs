//! Push notifications (port of `util/notifer/*`, `util/proxy/PushPlusUtil.py`,
//! `app_cmd/config/NotifierConfig.py`). Every channel's base URL is configurable
//! through [`NotifyEndpoints`] so tests can target a loopback mock.
use base64::Engine;
use crate::net::{BiliClient, Endpoints, HttpError};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub const BARK_ICON: &str =
    "https://raw.githubusercontent.com/CDDKL/biliTickerBuy-rs/refs/heads/main/assets/icon.ico";
pub const MALL_URL: &str = "https://mall.bilibili.com/neul/index.html?page=box_me&noTitleBar=1";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotifyEndpoints {
    pub bark: String,
    pub serverchan: String,
    pub telegram: String,
    pub pushplus: String,
    pub meow: String,
}
impl Default for NotifyEndpoints {
    fn default() -> Self {
        Self {
            bark: "https://api.day.app".into(),
            serverchan: "https://sctapi.ftqq.com".into(),
            telegram: "https://api.telegram.org".into(),
            pushplus: "http://www.pushplus.plus".into(),
            meow: "https://api.chuckfang.com".into(),
        }
    }
}
impl NotifyEndpoints {
    pub fn all(base: &str) -> Self {
        let b = base.trim_end_matches('/').to_string();
        Self {
            bark: b.clone(),
            serverchan: b.clone(),
            telegram: b.clone(),
            pushplus: b.clone(),
            meow: b,
        }
    }
}

/// Notifier settings (db keys match the Python `NotifierConfig`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct NotifierConfig {
    pub serverchan_key: String,
    #[serde(rename = "serverchan3ApiUrl")]
    pub serverchan3_api_url: String,
    pub pushplus_token: String,
    pub bark_token: String,
    pub ntfy_url: String,
    pub ntfy_username: String,
    pub ntfy_password: String,
    pub meow_nickname: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub notify_connect_timeout: f64,
    pub notify_read_timeout: f64,
    pub notify_retries: u32,
    pub notify_backoff: f64,
}
impl Default for NotifierConfig {
    fn default() -> Self {
        Self {
            serverchan_key: String::new(),
            serverchan3_api_url: String::new(),
            pushplus_token: String::new(),
            bark_token: String::new(),
            ntfy_url: String::new(),
            ntfy_username: String::new(),
            ntfy_password: String::new(),
            meow_nickname: String::new(),
            telegram_bot_token: String::new(),
            telegram_chat_id: String::new(),
            notify_connect_timeout: 5.0,
            notify_read_timeout: 10.0,
            notify_retries: 3,
            notify_backoff: 0.5,
        }
    }
}
impl NotifierConfig {
    /// `(connect, read)`; non-positive/NaN values fall back to the defaults.
    pub fn timeout(&self) -> (Duration, Duration) {
        let f =
            |v: f64, d: f64| Duration::from_secs_f64(if v.is_finite() && v > 0.0 { v } else { d });
        (
            f(self.notify_connect_timeout, 5.0),
            f(self.notify_read_timeout, 10.0),
        )
    }
    pub fn retry_params(&self) -> (u32, f64) {
        (
            self.notify_retries.max(1),
            if self.notify_backoff.is_finite() && self.notify_backoff >= 0.0 {
                self.notify_backoff
            } else {
                0.5
            },
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Channel {
    Bark {
        token: String,
    },
    ServerChanTurbo {
        token: String,
    },
    ServerChan3 {
        api_url: String,
    },
    PushPlus {
        token: String,
    },
    Ntfy {
        url: String,
        username: String,
        password: String,
    },
    MeoW {
        nickname: String,
    },
    Telegram {
        bot_token: String,
        chat_id: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub body: String,
    pub headers: Vec<(String, String)>,
}

fn json_req(url: String, v: Value) -> HttpRequest {
    HttpRequest {
        url,
        body: v.to_string(),
        headers: vec![("Content-Type".into(), "application/json".into())],
    }
}

impl Channel {
    pub fn build(&self, ep: &NotifyEndpoints, title: &str, message: &str) -> HttpRequest {
        match self {
            Channel::Bark { token } => {
                let url = if token.starts_with("http://") || token.starts_with("https://") {
                    format!("{}/{title}/{message}", token.trim_end_matches('/'))
                } else {
                    format!("{}/{token}/{title}/{message}", ep.bark)
                };
                json_req(
                    url,
                    json!({"icon": BARK_ICON, "group": "biliTickerBuy", "url": MALL_URL, "sound": "telegraph", "level": "critical", "volume": "10"}),
                )
            }
            Channel::ServerChanTurbo { token } => json_req(
                format!("{}/{token}.send", ep.serverchan),
                json!({"desp": message, "title": title}),
            ),
            Channel::ServerChan3 { api_url } => {
                json_req(api_url.clone(), json!({"title": title, "desp": message}))
            }
            Channel::PushPlus { token } => json_req(
                format!("{}/send", ep.pushplus),
                json!({"token": token, "content": message, "title": title}),
            ),
            Channel::MeoW { nickname } => json_req(
                format!("{}/{}", ep.meow, nickname.trim().trim_matches('/')),
                json!({"title": title, "msg": message}),
            ),
            Channel::Telegram { bot_token, chat_id } => json_req(
                format!("{}/bot{bot_token}/sendMessage", ep.telegram),
                json!({"chat_id": chat_id, "text": format!("<b>{title}</b>\n\n{message}"), "parse_mode": "HTML"}),
            ),
            Channel::Ntfy {
                url,
                username,
                password,
            } => {
                let mut headers = vec![("Priority".to_string(), "5".to_string())];
                if !title.is_empty() {
                    headers.push((
                        "Title".into(),
                        if title.is_ascii() {
                            title.into()
                        } else {
                            "Bili Ticket Notification".into()
                        },
                    ));
                }
                if !username.is_empty() && !password.is_empty() {
                    headers.push((
                        "Authorization".into(),
                        format!(
                            "Basic {}",
                            base64::engine::general_purpose::STANDARD
                                .encode(format!("{username}:{password}"))
                        ),
                    ));
                }
                HttpRequest {
                    url: url.clone(),
                    body: message.into(),
                    headers,
                }
            }
        }
    }
}

pub struct NotifierManager {
    pub endpoints: NotifyEndpoints,
    channels: Vec<(String, Channel)>,
    client: Arc<BiliClient>,
    stop: Arc<AtomicBool>,
    handles: Vec<JoinHandle<()>>,
}

impl NotifierManager {
    pub fn new(endpoints: NotifyEndpoints, timeout: (Duration, Duration)) -> Self {
        Self {
            endpoints,
            channels: vec![],
            client: Arc::new(BiliClient::with_timeouts(
                Endpoints::default(),
                timeout.0,
                timeout.1,
            )),
            stop: Default::default(),
            handles: vec![],
        }
    }

    pub fn from_config(c: &NotifierConfig, endpoints: NotifyEndpoints) -> Self {
        let mut m = Self::new(endpoints, c.timeout());
        let s = |v: &str| v.trim().to_string();
        if !s(&c.serverchan_key).is_empty() {
            m.register(
                "ServerChanTurbo",
                Channel::ServerChanTurbo {
                    token: s(&c.serverchan_key),
                },
            );
        }
        if !s(&c.serverchan3_api_url).is_empty() {
            m.register(
                "ServerChan3",
                Channel::ServerChan3 {
                    api_url: s(&c.serverchan3_api_url),
                },
            );
        }
        if !s(&c.pushplus_token).is_empty() {
            m.register(
                "PushPlus",
                Channel::PushPlus {
                    token: s(&c.pushplus_token),
                },
            );
        }
        if !s(&c.bark_token).is_empty() {
            m.register(
                "Bark",
                Channel::Bark {
                    token: s(&c.bark_token),
                },
            );
        }
        if !s(&c.ntfy_url).is_empty() {
            m.register(
                "Ntfy",
                Channel::Ntfy {
                    url: s(&c.ntfy_url),
                    username: s(&c.ntfy_username),
                    password: c.ntfy_password.clone(),
                },
            );
        }
        if !s(&c.meow_nickname).is_empty() {
            m.register(
                "MeoW",
                Channel::MeoW {
                    nickname: s(&c.meow_nickname),
                },
            );
        }
        if !s(&c.telegram_bot_token).is_empty() && !s(&c.telegram_chat_id).is_empty() {
            m.register(
                "Telegram",
                Channel::Telegram {
                    bot_token: s(&c.telegram_bot_token),
                    chat_id: s(&c.telegram_chat_id),
                },
            );
        }
        m
    }

    pub fn register(&mut self, name: &str, ch: Channel) {
        self.channels.retain(|(n, _)| n != name);
        self.channels.push((name.into(), ch));
    }
    pub fn names(&self) -> Vec<String> {
        self.channels.iter().map(|(n, _)| n.clone()).collect()
    }

    fn send(
        client: &BiliClient,
        ep: &NotifyEndpoints,
        ch: &Channel,
        title: &str,
        msg: &str,
    ) -> Result<(), String> {
        let r = ch.build(ep, title, msg);
        let h: Vec<(&str, &str)> = r
            .headers
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let resp = client
            .post_body_with(&r.url, &r.body, &h)
            .map_err(|e| e.to_string())?;
        let resp = resp
            .error_for_status()
            .map_err(|e: HttpError| e.to_string())?;
        if let Channel::MeoW { .. } = ch {
            let v = resp.json().map_err(|e| e.to_string())?;
            if v.get("status").and_then(Value::as_i64) != Some(200) {
                return Err(format!("MeoW push failed: {v}"));
            }
        }
        Ok(())
    }

    /// One channel, up to `retries` attempts with exponential backoff (0.5→1→2s…).
    pub fn send_once_sync(
        &self,
        name: &str,
        title: &str,
        msg: &str,
        retries: u32,
        backoff: f64,
    ) -> bool {
        let Some((_, ch)) = self.channels.iter().find(|(n, _)| n == name) else {
            return false;
        };
        let attempts = retries.max(1);
        for a in 1..=attempts {
            if Self::send(&self.client, &self.endpoints, ch, title, msg).is_ok() {
                return true;
            }
            if a < attempts {
                std::thread::sleep(Duration::from_secs_f64(backoff * 2f64.powi(a as i32 - 1)));
            }
        }
        false
    }

    /// Blocking send on every channel; returns name → delivered (registration order).
    pub fn send_all_sync(
        &self,
        title: &str,
        msg: &str,
        retries: u32,
        backoff: f64,
    ) -> Vec<(String, bool)> {
        self.names()
            .into_iter()
            .map(|n| {
                let ok = self.send_once_sync(&n, title, msg, retries, backoff);
                (n, ok)
            })
            .collect()
    }

    /// Background resend loops: each channel retries every `interval` until delivered
    /// (ntfy keeps repeating with a counter) for at most `duration`.
    pub fn start_all(
        &mut self,
        title: &str,
        content: &str,
        interval: Duration,
        duration: Duration,
    ) {
        for (_, ch) in self.channels.clone() {
            let (client, ep, stop) = (
                self.client.clone(),
                self.endpoints.clone(),
                self.stop.clone(),
            );
            let (title, content) = (title.to_string(), content.to_string());
            self.handles.push(std::thread::spawn(move || {
                let end = Instant::now() + duration;
                let mut count = 0u64;
                let total = (duration.as_secs() / interval.as_secs().max(1)).max(1);
                while Instant::now() < end && !stop.load(Ordering::SeqCst) {
                    count += 1;
                    let left = end.saturating_duration_since(Instant::now()).as_secs();
                    let msg = format!("{content} [#{count}, 剩余 {}分{}秒]", left / 60, left % 60);
                    let repeat = matches!(ch, Channel::Ntfy { .. });
                    let t = if repeat {
                        format!("{title} ({count}/{total})")
                    } else {
                        title.clone()
                    };
                    let ok = Self::send(&client, &ep, &ch, &t, &msg).is_ok();
                    if ok && !repeat {
                        break;
                    }
                    let step = Duration::from_millis(100);
                    let mut waited = Duration::ZERO;
                    while waited < interval && !stop.load(Ordering::SeqCst) {
                        std::thread::sleep(step.min(interval));
                        waited += step;
                    }
                }
            }));
        }
    }

    pub fn stop_all(&self) {
        self.stop.store(true, Ordering::SeqCst)
    }

    /// Wait up to `timeout` for background loops; returns true if all finished.
    pub fn join_all(&mut self, timeout: Duration) -> bool {
        let end = Instant::now() + timeout;
        while Instant::now() < end {
            if self.handles.iter().all(|h| h.is_finished()) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let done = self.handles.iter().all(|h| h.is_finished());
        if done {
            for h in self.handles.drain(..) {
                let _ = h.join();
            }
        }
        done
    }
}
