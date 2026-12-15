//! Log snapshot and SSE streaming routes.
use crate::error::ApiResult;
use crate::state::AppState;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::IntoResponse;
use axum::routing::get;
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

/// Registers the log-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/logs", get(log_snapshot))
        .route("/logs/stream", get(log_stream))
}

/// Filtering parameters for log snapshots and streams.
#[derive(Deserialize)]
struct LogQuery {
    #[serde(default)]
    task: Option<u64>,
    #[serde(default)]
    after: Option<u64>,
}

/// Returns whether a log event matches the task filter and sequence cursor.
fn matches(ev: &Value, q: &LogQuery) -> bool {
    q.task.map_or(true, |t| ev["task_id"] == json!(t))
        && q.after
            .map_or(true, |a| ev["seq"].as_u64().unwrap_or(0) > a)
}

/// Returns buffered log events matching the query filters.
async fn log_snapshot(State(s): State<AppState>, Query(q): Query<LogQuery>) -> ApiResult {
    Ok(Json(json!(s
        .0
        .log
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches(e, &q))
        .cloned()
        .collect::<Vec<_>>())))
}

/// SSE: replay buffered events (respecting `after` / `Last-Event-ID` style resume), then live.
async fn log_stream(
    State(s): State<AppState>,
    Query(q): Query<LogQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let resume = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let q = LogQuery {
        after: resume.or(q.after),
        ..q
    };
    let (backlog, rx) = {
        let log = s.0.log.lock().unwrap(); // subscribe under the lock: no gap, no duplicates
        (
            log.iter()
                .filter(|e| matches(e, &q))
                .cloned()
                .collect::<Vec<_>>(),
            s.0.tx.subscribe(),
        )
    };
    let last = backlog
        .last()
        .and_then(|e| e["seq"].as_u64())
        .unwrap_or(q.after.unwrap_or(0));
    let task = q.task;
    let live = BroadcastStream::new(rx).filter_map(move |r| {
        r.ok().filter(|e| {
            task.map_or(true, |t| e["task_id"] == json!(t)) && e["seq"].as_u64().unwrap_or(0) > last
        })
    });
    let stream = tokio_stream::iter(backlog).chain(live).map(|e| {
        Ok::<_, std::convert::Infallible>(
            Event::default()
                .id(e["seq"].to_string())
                .event("log")
                .data(e.to_string()),
        )
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
