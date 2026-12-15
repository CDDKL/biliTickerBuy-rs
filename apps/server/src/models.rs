//! Shared domain models for persisted tasks and task-start requests.
use bili_core::engine::RunParams as RuntimeRunParams;
use bili_core::ticket::Selection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

/// A saved ticket-buying task, including the ticket selection needed to edit it
/// and the runtime status/result shown on its card.
#[derive(Clone, Serialize, Deserialize)]
pub struct TaskEntry {
    /// Persistent task identifier assigned from the monotonically increasing task sequence.
    pub id: u64,
    /// Generated config filename (under `<data_dir>/configs/`) shared with this task.
    pub name: String,
    /// UID of the account selected for the task.
    #[serde(default)]
    pub account_uid: String,
    /// Display name of the selected account.
    #[serde(default)]
    pub account_name: String,
    /// Project lookup input stored for editing the task.
    #[serde(default)]
    pub project_input: String,
    /// Selected sales date, when the project requires one.
    #[serde(default)]
    pub date: Option<String>,
    /// Bilibili project identifier.
    #[serde(default)]
    pub project_id: i64,
    /// Project page URL used to reopen the task draft.
    #[serde(default)]
    pub project_url: String,
    /// Human-readable project name.
    #[serde(default)]
    pub project_name: String,
    /// Ticket tier display text.
    #[serde(default)]
    pub ticket_display: String,
    /// Ticket sale start text from the generated config.
    #[serde(default)]
    pub sale_start: String,
    /// Selected ticket tier index.
    #[serde(default)]
    pub ticket_index: usize,
    /// Selected buyer indices.
    #[serde(default)]
    pub buyer_indices: Vec<usize>,
    /// Selected shipping address index.
    #[serde(default)]
    pub address_index: usize,
    /// Buyer display name.
    #[serde(default)]
    pub buyer: String,
    /// Buyer telephone number.
    #[serde(default)]
    pub tel: String,
    /// Optional Beijing start time (`YYYY-MM-DD HH:MM:SS`).
    #[serde(default)]
    pub time_start: String,
    /// Request interval in milliseconds.
    #[serde(default)]
    pub interval_ms: u64,
    /// Maximum retry limit per round.
    #[serde(default)]
    pub retry_limit: usize,
    /// Optional cap on retry rounds.
    #[serde(default)]
    pub max_rounds: Option<usize>,
    /// Whether to send success notifications.
    #[serde(default = "yes")]
    pub notify: bool,
    /// Whether to pre-arm before the sale starts.
    #[serde(default = "yes")]
    pub prearm: bool,
    /// Whether the task uses an isolated Clash node listener.
    #[serde(default)]
    pub use_clash_proxy: bool,
    /// Persisted Clash listener URL for this task, when enabled.
    #[serde(default)]
    pub clash_proxy_url: Option<String>,
    /// Creation timestamp in milliseconds since the Unix epoch.
    #[serde(default)]
    pub created_at: u64,
    /// Last update timestamp in milliseconds since the Unix epoch.
    #[serde(default)]
    pub updated_at: u64,
    /// Current task status (`idle`, `running`, `queued`, `success`, `failed`, `stopped`, ...).
    #[serde(default)]
    pub status: String,
    /// Last run result summary shown on the task card.
    #[serde(default)]
    pub result: Option<Value>,
    /// Live stop flag for the active run; never serialized.
    #[serde(skip)]
    pub running: Option<Arc<AtomicBool>>,
}

/// Serde default helper that enables boolean flags missing from older task records.
pub fn yes() -> bool {
    true
}

/// Request body shared by task creation and editing endpoints.
#[derive(Clone, Deserialize)]
pub struct StartBody {
    /// Legacy batch-start config filenames.
    #[serde(default)]
    pub configs: Vec<String>,
    /// Optional Beijing start time (`YYYY-MM-DD HH:MM:SS`).
    #[serde(default)]
    pub time_start: String,
    /// Optional request interval override in milliseconds.
    #[serde(default)]
    pub interval_ms: Option<u64>,
    /// Optional retry limit override.
    #[serde(default)]
    pub retry_limit: Option<usize>,
    /// Optional retry-round cap override.
    #[serde(default)]
    pub max_rounds: Option<usize>,
    /// Whether to send success notifications.
    #[serde(default = "yes")]
    pub notify: bool,
    /// Whether to pre-arm before the sale starts.
    #[serde(default = "yes")]
    pub prearm: bool,
    /// Optional per-task Clash proxy toggle.
    #[serde(default)]
    pub use_clash_proxy: Option<bool>,
    /// Selected account UID for a new task draft.
    #[serde(default)]
    pub account_uid: Option<String>,
    /// Project lookup input for a new task draft.
    #[serde(default)]
    pub project_input: String,
    /// Selected sales date for a new task draft.
    #[serde(default)]
    pub date: Option<String>,
    /// Resolved project identifier for a new task draft.
    #[serde(default)]
    pub project_id: Option<i64>,
    /// Selected ticket tier index.
    #[serde(default)]
    pub ticket_index: Option<usize>,
    /// Selected buyer indices.
    #[serde(default)]
    pub buyer_indices: Option<Vec<usize>>,
    /// Selected shipping address index.
    #[serde(default)]
    pub address_index: Option<usize>,
    /// Buyer display name.
    #[serde(default)]
    pub buyer: Option<String>,
    /// Buyer telephone number.
    #[serde(default)]
    pub tel: Option<String>,
    /// Buyer contact phone stored in config.
    #[serde(default)]
    pub phone: Option<String>,
}

impl StartBody {
    /// Returns whether this request creates one task from a ticket selection.
    pub fn is_draft(&self) -> bool {
        self.project_id.is_some()
            || self.account_uid.is_some()
            || !self.project_input.trim().is_empty()
    }

    /// Extracts the ticket/buyer/address selection from a draft body, returning `None`
    /// when any required field is absent.
    pub fn selection(&self) -> Option<Selection> {
        Some(Selection {
            ticket_index: self.ticket_index?,
            buyer_indices: self.buyer_indices.clone()?,
            address_index: self.address_index?,
            buyer: self.buyer.clone()?,
            tel: self.tel.clone()?,
            phone: self.phone.clone(),
        })
    }
}

/// Fully resolved per-run parameters stored on each task.
#[derive(Clone)]
pub struct RunParams {
    /// Shared core engine parameters resolved against persisted settings.
    pub base: RuntimeRunParams,
    /// Server-only Clash node egress toggle.
    pub use_clash_proxy: bool,
}

impl RunParams {
    /// Pairs shared runtime parameters with the server-only Clash toggle.
    pub fn new(base: RuntimeRunParams, use_clash_proxy: bool) -> Self {
        Self {
            base,
            use_clash_proxy,
        }
    }
}

impl std::ops::Deref for RunParams {
    type Target = RuntimeRunParams;

    /// Exposes shared run-parameter fields directly on the server wrapper.
    fn deref(&self) -> &Self::Target {
        &self.base
    }
}
