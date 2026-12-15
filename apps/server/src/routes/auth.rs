//! Authentication routes: login state, QR login, cookie import, phone, accounts.
use crate::error::{bad, blocking, upstream, ApiResult};
use crate::state::AppState;
use axum::extract::{Path, State};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use bili_core::auth::{Cookie, QrPollResult};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

/// Registers the auth-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/auth/state", get(auth_state))
        .route("/auth/qr", post(qr_start))
        .route("/auth/qr/poll", post(qr_poll))
        .route("/auth/cookies", post(import_cookies))
        .route("/auth/phone", put(set_phone))
        .route("/accounts/{uid}", delete(remove_account))
}

/// Returns the active login state, account list, and stored contact phone.
async fn auth_state(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let m = &s.0.cookies;
        let accounts: Vec<Value> = m
            .get_accounts()
            .iter()
            .map(|a| {
                json!({"uid": a.uid, "name": a.name, "face": a.face, "level": a.level, "is_vip": a.is_vip})
            })
            .collect();
        let me = match m.get_cookies(false) {
            Ok(c) if !c.is_empty() => bili_core::auth::fetch_user_info(&s.client(), &c)
                .ok()
                .filter(|a| !a.uid.is_empty() && a.uid != "null"),
            _ => None,
        };
        Ok(Json(json!({
            "logged_in": me.is_some(),
            "uid": me.as_ref().map(|a| a.uid.clone()),
            "name": me.as_ref().map(|a| a.name.clone()),
            "level": me.as_ref().map(|a| a.level),
            "accounts": accounts,
            "phone": m.phone().unwrap_or_default()
        })))
    })
    .await
}

/// Starts a QR-code login session and returns its login URL and key.
async fn qr_start(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let q = bili_core::auth::start_qr_login(&s.client(), 3, Duration::from_millis(300))
            .map_err(upstream)?;
        Ok(Json(
            json!({"login_url": q.login_url, "qrcode_key": q.qrcode_key}),
        ))
    })
    .await
}

/// Request body for polling a QR login session.
#[derive(Deserialize)]
struct QrPollBody {
    qrcode_key: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

/// Polls one QR login session and stores the account cookies once confirmed.
async fn qr_poll(State(s): State<AppState>, Json(b): Json<QrPollBody>) -> ApiResult {
    blocking(move || {
        let c = s.client();
        let t = Duration::from_millis(b.timeout_ms.unwrap_or(2000).min(10_000));
        match bili_core::auth::poll_qr_login(&c, &b.qrcode_key, t, Duration::from_millis(500))
            .map_err(bad)?
        {
            QrPollResult::Confirmed { cookies } => {
                let a =
                    s.0.cookies
                        .add_account(&c, cookies.clone())
                        .map_err(upstream)?;
                s.0.cookies.set_cookies(&cookies).map_err(upstream)?;
                s.emit(
                    None,
                    json!({"kind": "log", "message": format!("登录成功：{}", a.name)}),
                );
                Ok(Json(
                    json!({"status": "confirmed", "uid": a.uid, "name": a.name}),
                ))
            }
            QrPollResult::Failed { code, message } => Ok(Json(
                json!({"status": "failed", "code": code, "message": message}),
            )),
            QrPollResult::Timeout { message } => {
                Ok(Json(json!({"status": "pending", "message": message})))
            }
        }
    })
    .await
}

/// Accept either a `name=value; name2=value2` header string or a JSON cookie list.
pub fn parse_cookie_input(v: &Value) -> Vec<Cookie> {
    if let Some(s) = v.as_str() {
        let s = s.trim();
        if s.starts_with('[') {
            return serde_json::from_str::<Value>(s)
                .map(|v| parse_cookie_input(&v))
                .unwrap_or_default();
        }
        return s
            .split(';')
            .filter_map(|kv| kv.trim().split_once('='))
            .filter(|(k, _)| !k.trim().is_empty())
            .map(|(k, v)| Cookie {
                name: k.trim().into(),
                value: v.trim().into(),
            })
            .collect();
    }
    serde_json::from_value(v.clone()).unwrap_or_default()
}

/// Imports cookies from a header string or JSON list and stores the resulting account.
async fn import_cookies(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let cookies = parse_cookie_input(b.get("cookies").unwrap_or(&Value::Null));
    if cookies.is_empty() {
        return Err(bad("未解析到任何 cookie"));
    }
    blocking(move || {
        let a =
            s.0.cookies
                .add_account(&s.client(), cookies.clone())
                .map_err(upstream)?;
        if a.uid.is_empty() || a.uid == "null" {
            return Err(bad("cookie 无效：未登录"));
        }
        s.0.cookies.set_cookies(&cookies).map_err(upstream)?;
        s.emit(
            None,
            json!({"kind": "log", "message": format!("已导入 cookie：{}", a.name)}),
        );
        Ok(Json(json!({"uid": a.uid, "name": a.name})))
    })
    .await
}

/// Stores the contact phone number used in generated ticket configs.
async fn set_phone(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let p = b["phone"].as_str().unwrap_or("").trim().to_string();
    s.0.cookies.set_phone(&p).map_err(upstream)?;
    Ok(Json(json!({"phone": p})))
}

/// Removes a saved account by UID.
async fn remove_account(State(s): State<AppState>, Path(uid): Path<String>) -> ApiResult {
    s.0.cookies.remove_account(&uid).map_err(bad)?;
    Ok(Json(json!({"removed": uid})))
}
