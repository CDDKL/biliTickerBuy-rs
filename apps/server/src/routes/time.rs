//! Clock state and synchronization routes.
use crate::error::{blocking, ApiResult};
use crate::state::AppState;
use axum::extract::State;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::json;

/// Registers the time-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/time", get(time_state))
        .route("/time/sync", post(time_sync))
}

/// Returns the current time offset, active source, and configured NTP servers.
async fn time_state(State(s): State<AppState>) -> ApiResult {
    let t = s.0.time.lock().unwrap();
    Ok(Json(json!({
        "timeoffset": t.timeoffset,
        "source": t.countdown_time_source(),
        "ntp_servers": t.ntp_servers
    })))
}

/// Re-runs NTP synchronization when enabled and persists the updated clock state.
async fn time_sync(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let mut t = s.0.time.lock().unwrap().clone();
        if !t.ntp_servers.is_empty() {
            t.sync_time(None);
        }
        let out = json!({"timeoffset": t.timeoffset, "source": t.countdown_time_source()});
        *s.0.time.lock().unwrap() = t;
        Ok(Json(out))
    })
    .await
}
