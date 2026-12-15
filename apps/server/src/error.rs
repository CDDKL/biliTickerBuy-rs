//! Shared API error type and blocking-task helper.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde_json::{json, Value};

/// HTTP error returned by API handlers as `{"error": "..."}`.
#[derive(Debug)]
pub struct ApiError(pub StatusCode, pub String);

impl IntoResponse for ApiError {
    /// Serializes the error status and message as a JSON response body.
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

/// Builds a `400 Bad Request` API error from any displayable message.
pub fn bad(m: impl ToString) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, m.to_string())
}

/// Builds a `502 Bad Gateway` API error from any displayable message.
pub fn upstream(m: impl ToString) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, m.to_string())
}

/// JSON success response type shared by API handlers.
pub type ApiResult = Result<Json<Value>, ApiError>;

/// Runs a blocking closure on Tokio's blocking pool, propagating panics as task panics.
pub async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f)
        .await
        .expect("blocking task panicked")
}
