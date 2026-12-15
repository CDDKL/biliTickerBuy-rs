//! Paginated log snapshots and SSE streaming routes.
use crate::error::ApiResult;
use crate::state::{AppState, LOG_CAP};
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

/// Default number of events returned by one `GET /api/logs` page.
const DEFAULT_LIMIT: usize = 200;
/// Upper bound accepted for the `limit` query parameter.
const MAX_LIMIT: usize = 1000;

/// Registers the log-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/logs", get(log_snapshot))
        .route("/logs/stream", get(log_stream))
}

/// Pagination and filter parameters for log snapshots.
#[derive(Deserialize)]
struct LogPageQuery {
    #[serde(default)]
    task: Option<u64>,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    before: Option<u64>,
    #[serde(default)]
    after: Option<u64>,
    #[serde(default)]
    limit: Option<usize>,
}

/// Filter and resume parameters for the SSE log stream.
#[derive(Deserialize)]
struct LogStreamQuery {
    #[serde(default)]
    task: Option<u64>,
    #[serde(default)]
    after: Option<u64>,
}

/// Normalizes the optional search text into a lowercase substring needle.
fn search_needle(text: Option<&str>) -> Option<String> {
    text.map(|t| t.trim().to_lowercase())
        .filter(|t| !t.is_empty())
}

/// Returns whether an event matches the task filter and optional lowercase needle.
fn matches(ev: &Value, task: Option<u64>, needle: Option<&str>) -> bool {
    task.map_or(true, |t| ev["task_id"] == json!(t))
        && needle.map_or(true, |n| {
            ev["message"]
                .as_str()
                .map(|m| m.to_lowercase().contains(n))
                .unwrap_or(false)
        })
}

/// Returns the event sequence number, defaulting to zero for malformed rows.
fn seq_of(ev: &Value) -> u64 {
    ev["seq"].as_u64().unwrap_or(0)
}

/// Returns a cursor-paginated page of buffered log events plus totals for the active filters.
///
/// Without `after`, the newest `limit` matching events before `before` are returned in ascending
/// order (the default latest page). With `after`, the earliest matching events after that cursor
/// are returned. `total` always counts all buffered events matching `task`/`text`, ignoring
/// cursors, so clients can size a virtualized scrollbar without loading every event.
async fn log_snapshot(State(s): State<AppState>, Query(q): Query<LogPageQuery>) -> ApiResult {
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let needle = search_needle(q.text.as_deref());
    let log = s.0.log.lock().unwrap();
    let matching = log
        .iter()
        .filter(|e| matches(e, q.task, needle.as_deref()))
        .collect::<Vec<_>>();
    let total = matching.len();
    let latest_seq = log.iter().map(seq_of).max().unwrap_or(0);
    let mut task_ids = log
        .iter()
        .filter_map(|e| e["task_id"].as_u64())
        .collect::<Vec<_>>();
    task_ids.sort_unstable();
    task_ids.dedup();

    let cursor = matching
        .iter()
        .copied()
        .filter(|e| {
            let seq = seq_of(e);
            q.before.map_or(true, |b| seq < b) && q.after.map_or(true, |a| seq > a)
        })
        .collect::<Vec<_>>();
    let has_more = cursor.len() > limit;
    let page = if q.after.is_some() {
        cursor.iter().take(limit).cloned().collect::<Vec<_>>()
    } else {
        cursor
            .iter()
            .skip(cursor.len().saturating_sub(limit))
            .cloned()
            .collect::<Vec<_>>()
    };
    Ok(Json(json!({
        "events": page,
        "total": total,
        "limit": limit,
        "has_more": has_more,
        "capacity": LOG_CAP,
        "latest_seq": latest_seq,
        "task_ids": task_ids,
    })))
}

/// SSE: replay buffered events after `after` / `Last-Event-ID`, then stream live matches.
async fn log_stream(
    State(s): State<AppState>,
    Query(q): Query<LogStreamQuery>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let resume = headers
        .get("last-event-id")
        .and_then(|v| v.to_str().ok()?.parse().ok());
    let after = resume.or(q.after);
    let (backlog, rx) = {
        let log = s.0.log.lock().unwrap(); // subscribe under the lock: no gap, no duplicates
        (
            log.iter()
                .filter(|e| q.task.map_or(true, |t| e["task_id"] == json!(t)))
                .filter(|e| after.map_or(true, |a| seq_of(e) > a))
                .cloned()
                .collect::<Vec<_>>(),
            s.0.tx.subscribe(),
        )
    };
    let last = backlog.last().map(seq_of).unwrap_or(after.unwrap_or(0));
    let task = q.task;
    let live = BroadcastStream::new(rx).filter_map(move |r| {
        r.ok()
            .filter(|e| task.map_or(true, |t| e["task_id"] == json!(t)) && seq_of(e) > last)
    });
    let stream = tokio_stream::iter(backlog).chain(live).map(|e| {
        Ok::<_, std::convert::Infallible>(
            Event::default()
                .id(seq_of(&e).to_string())
                .event("log")
                .data(e.to_string()),
        )
    });
    Sse::new(stream).keep_alive(KeepAlive::default())
}
