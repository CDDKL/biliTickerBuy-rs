//! Shared application state, task/log storage, and server lifecycle hooks.
use crate::config::ServerConfig;
use crate::services::tasks::load_tasks_file;
use bili_core::auth::{Cookie, CookieManager, KvStore};
use bili_core::net::{BiliClient, ClashManager, TimeUtil};
use bili_core::ticket::PurchaseContext;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::{broadcast, Mutex as AsyncMutex, Notify};

/// Maximum number of log events retained in the in-memory ring buffer.
pub(crate) const LOG_CAP: usize = 5000;

/// Shared inner state guarded by `Arc` and handed to every API handler.
pub struct Inner {
    /// Server configuration including data directory and upstream endpoints.
    pub cfg: ServerConfig,
    /// Persisted multi-account cookie manager.
    pub cookies: CookieManager,
    /// Persisted generic settings store.
    pub settings: KvStore,
    /// Saved task cards keyed by task id.
    pub tasks: Mutex<BTreeMap<u64, crate::models::TaskEntry>>,
    /// Ring buffer of emitted log/event payloads.
    pub log: Mutex<VecDeque<Value>>,
    /// Broadcast channel feeding SSE log subscribers.
    pub tx: broadcast::Sender<Value>,
    /// Monotonically increasing event sequence counter.
    pub seq: AtomicU64,
    /// Monotonically increasing task id counter.
    pub task_seq: AtomicU64,
    /// Cached purchase contexts keyed by `(account_uid, project_id)`.
    pub contexts: Mutex<BTreeMap<(String, i64), PurchaseContext>>,
    /// Mutable server-side time synchronization state.
    pub time: Mutex<TimeUtil>,
    /// Clash node listener pool manager.
    pub clash: ClashManager,
    /// Serializes Clash node allocation so concurrent tasks pick distinct least-used nodes.
    pub clash_assign: AsyncMutex<()>,
    /// Actual bound listen address recorded by `main` for self-update restarts.
    pub listen_addr: Mutex<Option<String>>,
    /// Wakes the graceful-shutdown future after a self-update replaces the install.
    pub shutdown: Notify,
    /// Serializes self-update requests so only one download/swap runs at a time.
    pub apply_update: AsyncMutex<()>,
    /// Set while a self-update is downloading or swapping files to block new task starts.
    pub update_in_progress: AtomicBool,
}

/// Clears the update-in-progress flag when a self-update request finishes or fails.
pub struct UpdateFlagGuard {
    /// State whose `update_in_progress` flag is reset on drop.
    pub state: AppState,
}

impl Drop for UpdateFlagGuard {
    /// Resets the update flag so tasks can start again.
    fn drop(&mut self) {
        self.state
            .0
            .update_in_progress
            .store(false, Ordering::SeqCst);
    }
}

/// Cheaply cloneable handle to the shared server state.
#[derive(Clone)]
pub struct AppState(pub(crate) Arc<Inner>);

impl AppState {
    /// Opens or creates the data directory, loads persisted cookies/settings/tasks,
    /// and prepares the Clash manager for the configured environment.
    pub fn new(cfg: ServerConfig) -> std::io::Result<Self> {
        std::fs::create_dir_all(cfg.data_dir.join("configs"))?;
        let cookies = CookieManager::new(KvStore::open(cfg.data_dir.join("cookies.json"))?);
        let settings = KvStore::open(cfg.data_dir.join("config.json"))?;
        let tasks = load_tasks_file(&cfg.data_dir)?;
        let max_id = tasks.keys().copied().max().unwrap_or(0);
        let mut time = TimeUtil::new(&cfg.endpoints.show);
        time.ntp_servers = cfg.ntp_servers.clone();
        let clash = if cfg.clash_config_override.is_some() || cfg.clash_binary_override.is_some() {
            ClashManager::with_executables(
                cfg.data_dir.join("clash-aux"),
                cfg.clash_config_override.clone(),
                cfg.clash_binary_override.clone(),
            )
        } else {
            ClashManager::new(cfg.data_dir.join("clash-aux"))
        };
        Ok(Self(Arc::new(Inner {
            cookies,
            settings,
            tasks: Mutex::new(tasks),
            log: Default::default(),
            tx: broadcast::channel(1024).0,
            seq: AtomicU64::new(0),
            task_seq: AtomicU64::new(max_id),
            contexts: Default::default(),
            time: Mutex::new(time),
            clash,
            clash_assign: AsyncMutex::new(()),
            listen_addr: Mutex::new(None),
            shutdown: Notify::new(),
            apply_update: AsyncMutex::new(()),
            update_in_progress: AtomicBool::new(false),
            cfg,
        })))
    }

    /// Records the actual bound listen address for self-update restarts.
    pub fn set_listen_addr(&self, addr: String) {
        *self.0.listen_addr.lock().unwrap() = Some(addr);
    }

    /// Waits until a self-update asks this server process to shut down.
    pub async fn wait_shutdown(&self) {
        self.0.shutdown.notified().await;
    }

    /// Signals the graceful-shutdown future to stop serving requests.
    pub(crate) fn request_shutdown(&self) {
        self.0.shutdown.notify_one();
    }

    /// Builds a Bilibili client preloaded with the active login cookies, if any.
    pub(crate) fn client(&self) -> BiliClient {
        let c = BiliClient::new(self.0.cfg.endpoints.clone());
        if let Ok(ck) = self.0.cookies.get_cookies(false) {
            c.set_cookie_header(bili_core::auth::cookies_header(&ck));
        }
        c
    }

    /// Builds a client preloaded with explicitly selected account cookies.
    pub(crate) fn client_with_cookies(&self, cookies: &[Cookie]) -> BiliClient {
        let c = BiliClient::new(self.0.cfg.endpoints.clone());
        if !cookies.is_empty() {
            c.set_cookie_header(bili_core::auth::cookies_header(cookies));
        }
        c
    }

    /// Appends to the shared log ring buffer and broadcast SSE subscribers.
    pub fn emit(&self, task_id: Option<u64>, mut ev: Value) {
        let seq = self.0.seq.fetch_add(1, Ordering::SeqCst) + 1;
        ev["seq"] = json!(seq);
        ev["task_id"] = json!(task_id);
        ev["ts"] = json!(std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as u64);
        let mut log = self.0.log.lock().unwrap();
        if log.len() >= LOG_CAP {
            log.pop_front();
        }
        log.push_back(ev.clone());
        let _ = self.0.tx.send(ev);
    }
}
