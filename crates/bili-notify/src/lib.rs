//! Push notifications (port of `util/notifer/*`). Builds transport-agnostic HTTP
//! requests; the actual sender (retry loop / interval / duration) is TODO.
use serde_json::{json, Value};

pub const BARK_ICON: &str =
    "https://raw.githubusercontent.com/mikumifa/biliTickerBuy/refs/heads/main/assets/icon.ico";
pub const MALL_URL: &str = "https://mall.bilibili.com/neul/index.html?page=box_me&noTitleBar=1";

#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub json: Value,
}

#[derive(Debug, Clone)]
pub enum Channel {
    Bark { token: String },
    ServerChanTurbo { token: String },
    ServerChan3 { api_url: String },
    Telegram { bot_token: String, chat_id: String },
}

impl Channel {
    pub fn build(&self, title: &str, message: &str) -> HttpRequest {
        match self {
            Channel::Bark { token } => {
                let url = if token.starts_with("http://") || token.starts_with("https://") {
                    format!("{}/{title}/{message}", token.trim_end_matches('/'))
                } else {
                    format!("https://api.day.app/{token}/{title}/{message}")
                };
                HttpRequest {
                    url,
                    json: json!({"icon": BARK_ICON, "group": "biliTickerBuy", "url": MALL_URL,
                    "sound": "telegraph", "level": "critical", "volume": "10"}),
                }
            }
            Channel::ServerChanTurbo { token } => HttpRequest {
                url: format!("https://sctapi.ftqq.com/{token}.send"),
                json: json!({"desp": message, "title": title}),
            },
            Channel::ServerChan3 { api_url } => HttpRequest {
                url: api_url.clone(),
                json: json!({"title": title, "desp": message}),
            },
            Channel::Telegram { bot_token, chat_id } => HttpRequest {
                url: format!("https://api.telegram.org/bot{bot_token}/sendMessage"),
                json: json!({"chat_id": chat_id, "text": format!("<b>{title}</b>\n\n{message}"), "parse_mode": "HTML"}),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bark_custom_server() {
        let r = Channel::Bark {
            token: "https://bark.example/k/".into(),
        }
        .build("t", "m");
        assert_eq!(r.url, "https://bark.example/k/t/m");
        assert_eq!(
            Channel::Bark { token: "k".into() }.build("t", "m").url,
            "https://api.day.app/k/t/m"
        );
    }
    #[test]
    fn telegram_html() {
        let r = Channel::Telegram {
            bot_token: "B".into(),
            chat_id: "1".into(),
        }
        .build("T", "M");
        assert_eq!(r.json["text"], "<b>T</b>\n\nM");
    }
}
