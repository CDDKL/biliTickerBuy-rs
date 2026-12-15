//! Ticket purchase engine and shared runtime.
//!
//! Owns the prepare → createV2 purchase flow, throttling/backoff, config and
//! persisted settings models, and the runtime assembly (HTTP clients, buy
//! options, clock sync, outcome summaries and notification delivery) reused by
//! any application built on `bili-core`.
pub mod buy_refresh_count;
pub mod config;
pub mod ctoken;
pub mod flow;
pub mod helpers;
pub mod multi;
pub mod page_gate;
pub mod payment;
pub mod runtime;
pub mod throttle;

pub use buy_refresh_count::{
    RefreshCountScheduler, DEFAULT_REFRESH_INTERVAL_MAX_COUNT,
    DEFAULT_REFRESH_INTERVAL_MIN_COUNT,
};
pub use config::*;
pub use flow::{BuyEvent, BuyOptions, BuyOutcome, Buyer, PageGateOptions, TimeUtilClock};
pub use runtime::*;
