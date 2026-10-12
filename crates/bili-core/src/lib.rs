//! Shared types and Bilibili 会员购 error codes (port of `util/ErrorCodes.py`).
pub mod error_codes;
pub use error_codes::ErrorCodes;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Other(String),
}
pub type Result<T> = std::result::Result<T, Error>;
