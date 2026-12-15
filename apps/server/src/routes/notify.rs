//! Notification test route.
use crate::error::{blocking, ApiResult};
use crate::services::settings::notifier_config;
use crate::state::AppState;
use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use bili_core::notify::NotifierManager;
use serde_json::json;

/// Registers the notification-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/notify/test", post(notify_test))
}

/// Sends a test notification through every configured channel.
async fn notify_test(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let c = notifier_config(&s);
        let m = NotifierManager::from_config(&c, s.0.cfg.notify_endpoints.clone());
        let (r, b) = c.retry_params();
        let res = m.send_all_sync("biliTickerBuy 测试推送", "这是一条测试消息", r, b);
        Ok(Json(json!(res
            .into_iter()
            .map(|(n, ok)| json!({"name": n, "ok": ok}))
            .collect::<Vec<_>>())))
    })
    .await
}
