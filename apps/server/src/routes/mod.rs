//! HTTP route assembly for the local API.
mod auth;
mod configs;
mod logs;
mod notify;
mod proxy;
mod settings;
mod tasks;
mod time;
mod update;

pub use auth::parse_cookie_input;

use crate::error::ApiResult;
use crate::state::AppState;
use crate::VERSION;
use axum::extract::Path;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{json, Value};

/// Builds the `/api` router, merging each domain's routes and serving the Web UI when configured.
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/errcode/{code}", get(errcode))
        .merge(auth::routes())
        .merge(configs::routes())
        .merge(tasks::routes())
        .merge(logs::routes())
        .merge(settings::routes())
        .merge(notify::routes())
        .merge(proxy::routes())
        .merge(update::routes())
        .merge(time::routes());
    let mut app = Router::new().nest("/api", api);
    if let Some(dist) = state.0.cfg.web_dist.clone() {
        let index = dist.join("index.html");
        app = app.fallback_service(
            tower_http::services::ServeDir::new(dist)
                .fallback(tower_http::services::ServeFile::new(index)),
        );
    }
    app.with_state(state)
}

/// Health-check handler reporting the application name and version.
async fn health() -> Json<Value> {
    Json(json!({"ok": true, "app": "biliTickerBuy", "version": VERSION}))
}

/// Maps a Bilibili 会员购 error code to its user-facing message.
async fn errcode(Path(c): Path<i64>) -> ApiResult {
    Ok(Json(
        json!({"code": c, "message": bili_core::net::ErrorCodes::get_message_or_unknown(c)}),
    ))
}
