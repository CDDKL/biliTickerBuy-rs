//! Local API for the Web UI, built on `axum` and organized into modules.
//! All Bilibili / notify / update URLs are configurable so tests run fully offline.
mod config;
mod error;
mod models;
mod routes;
mod services;
mod state;
mod util;

pub use config::ServerConfig;
pub use routes::{parse_cookie_input, router};
pub use state::AppState;

/// Crate version reported by `/api/health` and used for update checks.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
