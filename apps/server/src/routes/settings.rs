//! Settings read/write routes.
use crate::error::{bad, upstream, ApiResult};
use crate::services::settings::{current_settings, notifier_config, validate_misc_setting};
use crate::state::AppState;
use axum::extract::State;
use axum::routing::get;
use axum::{Json, Router};
use bili_core::notify::NotifierConfig;
use serde_json::Value;

/// Registers the settings-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new().route("/settings", get(get_settings).put(put_settings))
}

/// Returns the full persisted settings document.
async fn get_settings(State(s): State<AppState>) -> ApiResult {
    Ok(Json(current_settings(&s)))
}

/// Validates and merges incoming notify and misc settings into the store.
async fn put_settings(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let incoming = b.as_object().ok_or_else(|| bad("需要 JSON 对象"))?;
    let mut merged_notify = serde_json::to_value(notifier_config(&s)).unwrap();
    let mut misc_updates: Vec<(String, Value)> = Vec::new();
    for (k, v) in incoming {
        if bili_core::engine::is_notify_key(k) {
            merged_notify[k] = v.clone();
        } else if bili_core::engine::is_misc_key(k) {
            misc_updates.push((k.clone(), validate_misc_setting(k, v)?));
        } else {
            return Err(bad(format!("未知设置项：{k}")));
        }
    }
    let parsed: NotifierConfig =
        serde_json::from_value(merged_notify).map_err(|e| bad(format!("设置格式错误：{e}")))?;
    let notify_value = serde_json::to_value(&parsed).unwrap();
    for k in bili_core::engine::setting_keys() {
        s.0.settings
            .insert(&k, notify_value[&k].clone())
            .map_err(upstream)?;
    }
    for (k, v) in misc_updates {
        s.0.settings.insert(&k, v).map_err(upstream)?;
    }
    Ok(Json(current_settings(&s)))
}
