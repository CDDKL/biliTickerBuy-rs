//! All reusable core logic for Bilibili 会员购 ticket purchasing.
//!
//! This is the single library entry point external applications should depend
//! on. It bundles every domain module so an app (like `btb-server`) only needs
//! to add `bili-core` as a dependency:
//!
//! - [`net`]: HTTP/H2/JA3 transport, proxy pool/Clash management, clock sync and
//!   会员购 error codes.
//! - [`auth`]: QR login, cookie/account management and TinyDB-format storage.
//! - [`ticket`]: project/ticket/buyer/address lookup and ticket-config generation.
//! - [`engine`]: purchase flow, throttling, persisted settings and runtime assembly.
//! - [`notify`]: push notification channels and delivery.
//! - [`update`]: release discovery and local self-update installation.
//!
//! The [`prelude`] re-exports the high-level types needed to assemble a custom
//! frontend, CLI, bot or automation on top of the core:
//!
//! ```rust,no_run
//! use bili_core::prelude::*;
//!
//! let settings = RuntimeSettings::defaults();
//! let proxies = effective_proxies(&settings)?;
//! let client = build_client(&Endpoints::from_env(), &settings, &proxies)?;
//! let _ = client;
//! # Ok::<(), String>(())
//! ```
pub mod auth;
pub mod engine;
pub mod net;
pub mod notify;
pub mod ticket;
pub mod update;

/// High-level re-exports for building applications on top of `bili-core`.
pub mod prelude {
    pub use crate::auth::{cookies_header, Cookie, CookieManager, KvStore};
    pub use crate::engine::flow::{BuyEvent, BuyOptions, BuyOutcome, Buyer};
    pub use crate::engine::{
        build_buy_options, build_client, effective_proxies, outcome_summary, prepare_time,
        run_buy_with_time, send_success_notifications, sync_time, RunOverrides, RunParams,
        RuntimeSettings, TicketConfig,
    };
    pub use crate::net::{BiliClient, Endpoints, ErrorCodes, ProxyManager, TimeUtil};
    pub use crate::notify::{NotifierConfig, NotifierManager, NotifyEndpoints};
    pub use crate::ticket::{fetch_purchase_context, PurchaseContext, Selection};
    pub use crate::update::{ApplyOutcome, Channel, InstallLayout, Platform, ReleaseInfo};
}
