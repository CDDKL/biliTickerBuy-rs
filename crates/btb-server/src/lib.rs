//! Local API for the Web UI (replaces the Gradio tabs in `tab/*.py`).
//! All Bilibili / notify / update URLs are configurable so tests run fully offline.
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Json, Router};
use bili_auth::{Cookie, CookieManager, KvStore, QrPollResult};
use bili_http::{BiliClient, Endpoints};
use bili_notify::{NotifierConfig, NotifierManager, NotifyEndpoints};
use bili_project::{PurchaseContext, Selection};
use bili_purchase::flow::{BuyOptions, BuyOutcome, Buyer, TimeUtilClock};
use bili_purchase::throttle::SharedLimiter;
use bili_proxy::{
    build_task_proxy_list, fetch_proxy_api, mask_proxy_api_url, ClashManager, ProxyTester,
    DEFAULT_MAX_CLASH_PROXY_PORTS,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::path::{Path as StdPath, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{broadcast, Mutex as AsyncMutex, Notify};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const LOG_CAP: usize = 5000;

#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub data_dir: PathBuf,
    pub web_dist: Option<PathBuf>,
    pub endpoints: Endpoints,
    pub notify_endpoints: NotifyEndpoints,
    pub releases_url: String,
    /// Installation directory used for self-update; `None` detects from the executable.
    pub update_install_dir: Option<PathBuf>,
    /// Whether the server restarts itself after replacing installation files.
    pub update_restart: bool,
    /// Empty = skip NTP (offline tests).
    pub ntp_servers: Vec<String>,
    /// Explicit Clash config path override; `None` uses env/platform discovery.
    pub clash_config_override: Option<PathBuf>,
    /// Explicit Mihomo binary override; `None` uses env/platform discovery.
    pub clash_binary_override: Option<PathBuf>,
}

impl ServerConfig {
    pub fn offline(base: &str, data_dir: PathBuf) -> Self {
        let missing_clash = data_dir.join("__offline_no_clash__.yaml");
        Self {
            data_dir,
            web_dist: None,
            endpoints: Endpoints::all(base),
            notify_endpoints: NotifyEndpoints::all(base),
            releases_url: format!("{}/repos/releases", base.trim_end_matches('/')),
            update_install_dir: None,
            update_restart: false,
            ntp_servers: vec![],
            clash_config_override: Some(missing_clash),
            clash_binary_override: None,
        }
    }
    /// `BTB_DATA_DIR`, `BTB_WEB_DIST`, `BTB_{SHOW,PASSPORT,API,MALL}_BASE`, `BTB_NOTIFY_BASE`,
    /// `BTB_RELEASES_URL`, `BTB_NTP_SERVERS` (comma list, `none` disables).
    pub fn from_env() -> Self {
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        Self {
            data_dir: get("BTB_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(".")),
            web_dist: get("BTB_WEB_DIST").map(PathBuf::from),
            endpoints: Endpoints::from_env(),
            notify_endpoints: get("BTB_NOTIFY_BASE")
                .map(|b| NotifyEndpoints::all(&b))
                .unwrap_or_default(),
            releases_url: get("BTB_RELEASES_URL")
                .unwrap_or_else(|| bili_update::GITHUB_RELEASES_API.into()),
            update_install_dir: None,
            update_restart: true,
            ntp_servers: match get("BTB_NTP_SERVERS").as_deref() {
                Some("none") => vec![],
                Some(v) => v
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => bili_time::DEFAULT_NTP_SERVERS
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            },
            clash_config_override: None,
            clash_binary_override: None,
        }
    }
}

/// A saved ticket-buying task, including the ticket selection needed to edit it
/// and the runtime status/result shown on its card.
#[derive(Clone, Serialize, Deserialize)]
struct TaskEntry {
    id: u64,
    name: String,
    #[serde(default)]
    account_uid: String,
    #[serde(default)]
    account_name: String,
    #[serde(default)]
    project_input: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    project_id: i64,
    #[serde(default)]
    project_url: String,
    #[serde(default)]
    project_name: String,
    #[serde(default)]
    ticket_display: String,
    #[serde(default)]
    sale_start: String,
    #[serde(default)]
    ticket_index: usize,
    #[serde(default)]
    buyer_indices: Vec<usize>,
    #[serde(default)]
    address_index: usize,
    #[serde(default)]
    buyer: String,
    #[serde(default)]
    tel: String,
    #[serde(default)]
    time_start: String,
    #[serde(default)]
    interval_ms: u64,
    #[serde(default)]
    retry_limit: usize,
    #[serde(default)]
    max_rounds: Option<usize>,
    #[serde(default = "yes")]
    notify: bool,
    #[serde(default = "yes")]
    prearm: bool,
    #[serde(default)]
    use_clash_proxy: bool,
    #[serde(default)]
    clash_proxy_url: Option<String>,
    #[serde(default)]
    created_at: u64,
    #[serde(default)]
    updated_at: u64,
    #[serde(default)]
    status: String,
    #[serde(default)]
    result: Option<Value>,
    #[serde(skip)]
    running: Option<Arc<AtomicBool>>,
}

/// Current wall-clock time in milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

/// Loads saved tasks from `<data_dir>/tasks.json`; interrupted runs become stopped.
fn load_tasks_file(dir: &StdPath) -> std::io::Result<BTreeMap<u64, TaskEntry>> {
    let path = dir.join("tasks.json");
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let raw = std::fs::read_to_string(&path)?;
    let mut list: Vec<TaskEntry> =
        serde_json::from_str(&raw).map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    let mut map = BTreeMap::new();
    for mut t in list.drain(..) {
        t.running = None;
        if t.status == "running" || t.status == "queued" {
            t.status = "stopped".into();
            t.result = Some(json!({"message": "服务已重启"}));
        }
        if t.status.is_empty() {
            t.status = "idle".into();
        }
        map.insert(t.id, t);
    }
    Ok(map)
}

/// Persists the task list to `<data_dir>/tasks.json` while holding the task lock
/// so concurrent run completions cannot overwrite a newer snapshot.
fn persist_tasks(s: &AppState) -> std::io::Result<()> {
    let tasks = s.0.tasks.lock().unwrap();
    let list: Vec<&TaskEntry> = tasks.values().collect();
    let path = s.0.cfg.data_dir.join("tasks.json");
    std::fs::write(path, serde_json::to_string_pretty(&list).unwrap())
}

pub struct Inner {
    cfg: ServerConfig,
    cookies: CookieManager,
    settings: KvStore,
    tasks: Mutex<BTreeMap<u64, TaskEntry>>,
    log: Mutex<VecDeque<Value>>,
    tx: broadcast::Sender<Value>,
    seq: AtomicU64,
    task_seq: AtomicU64,
    contexts: Mutex<BTreeMap<(String, i64), PurchaseContext>>,
    time: Mutex<bili_time::TimeUtil>,
    clash: ClashManager,
    /// Serializes Clash node allocation so concurrent tasks pick distinct least-used nodes.
    clash_assign: AsyncMutex<()>,
    /// Actual bound listen address recorded by `main` for self-update restarts.
    listen_addr: Mutex<Option<String>>,
    /// Wakes the graceful-shutdown future after a self-update replaces the install.
    shutdown: Notify,
    /// Serializes self-update requests so only one download/swap runs at a time.
    apply_update: AsyncMutex<()>,
    /// Set while a self-update is downloading or swapping files to block new task starts.
    update_in_progress: AtomicBool,
}

/// Clears the update-in-progress flag when a self-update request finishes or fails.
struct UpdateFlagGuard {
    state: AppState,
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

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl AppState {
    pub fn new(cfg: ServerConfig) -> std::io::Result<Self> {
        std::fs::create_dir_all(cfg.data_dir.join("configs"))?;
        let cookies = CookieManager::new(KvStore::open(cfg.data_dir.join("cookies.json"))?);
        let settings = KvStore::open(cfg.data_dir.join("config.json"))?;
        let tasks = load_tasks_file(&cfg.data_dir)?;
        let max_id = tasks.keys().copied().max().unwrap_or(0);
        let mut time = bili_time::TimeUtil::new(&cfg.endpoints.show);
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
    fn request_shutdown(&self) {
        self.0.shutdown.notify_one();
    }
    fn client(&self) -> BiliClient {
        let c = BiliClient::new(self.0.cfg.endpoints.clone());
        if let Ok(ck) = self.0.cookies.get_cookies(false) {
            c.set_cookie_header(bili_auth::cookies_header(&ck));
        }
        c
    }
    /// Builds a client preloaded with explicitly selected account cookies.
    fn client_with_cookies(&self, cookies: &[Cookie]) -> BiliClient {
        let c = BiliClient::new(self.0.cfg.endpoints.clone());
        if !cookies.is_empty() {
            c.set_cookie_header(bili_auth::cookies_header(cookies));
        }
        c
    }
    /// Append to the shared log ring buffer and broadcast to SSE subscribers.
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

#[derive(Debug)]
pub struct ApiError(StatusCode, String);
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}
fn bad(m: impl ToString) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, m.to_string())
}
fn upstream(m: impl ToString) -> ApiError {
    ApiError(StatusCode::BAD_GATEWAY, m.to_string())
}
type ApiResult = Result<Json<Value>, ApiError>;

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(f)
        .await
        .expect("blocking task panicked")
}

pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route(
            "/health",
            get(|| async { Json(json!({"ok": true, "app": "biliTickerBuy", "version": VERSION})) }),
        )
        .route("/auth/state", get(auth_state))
        .route("/auth/qr", post(qr_start))
        .route("/auth/qr/poll", post(qr_poll))
        .route("/auth/cookies", post(import_cookies))
        .route("/auth/phone", put(set_phone))
        .route("/accounts/{uid}", delete(remove_account))
        .route("/project", get(project_context))
        .route("/configs", get(list_configs).post(generate_config))
        .route("/configs/{name}", get(read_config).delete(delete_config))
        .route("/tasks", get(list_tasks).post(start_tasks))
        .route(
            "/tasks/{id}",
            put(update_task).delete(delete_task),
        )
        .route("/tasks/{id}/start", post(start_task))
        .route("/tasks/{id}/config", get(task_config))
        .route("/tasks/{id}/stop", post(stop_task))
        .route("/logs", get(log_snapshot))
        .route("/logs/stream", get(log_stream))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/notify/test", post(notify_test))
        .route("/proxy/test", post(proxy_test))
        .route("/proxy/fetch", post(proxy_fetch))
        .route("/update", get(check_update))
        .route("/update/apply", post(apply_update))
        .route("/time", get(time_state))
        .route("/time/sync", post(time_sync))
        .route(
            "/errcode/{code}",
            get(|Path(c): Path<i64>| async move {
                Json(
                    json!({"code": c, "message": bili_core::ErrorCodes::get_message_or_unknown(c)}),
                )
            }),
        );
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

// ---------------- auth (tab/settings.py login section) ----------------
async fn auth_state(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let m = &s.0.cookies;
        let accounts: Vec<Value> = m.get_accounts().iter().map(|a| json!({"uid": a.uid, "name": a.name, "face": a.face, "level": a.level, "is_vip": a.is_vip})).collect();
        let me = match m.get_cookies(false) {
            Ok(c) if !c.is_empty() => bili_auth::fetch_user_info(&s.client(), &c).ok().filter(|a| !a.uid.is_empty() && a.uid != "null"),
            _ => None,
        };
        Ok(Json(json!({"logged_in": me.is_some(), "uid": me.as_ref().map(|a| a.uid.clone()), "name": me.as_ref().map(|a| a.name.clone()),
            "level": me.as_ref().map(|a| a.level), "accounts": accounts, "phone": m.phone().unwrap_or_default()})))
    }).await
}

async fn qr_start(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let q = bili_auth::start_qr_login(&s.client(), 3, Duration::from_millis(300))
            .map_err(upstream)?;
        Ok(Json(
            json!({"login_url": q.login_url, "qrcode_key": q.qrcode_key}),
        ))
    })
    .await
}

#[derive(Deserialize)]
struct QrPollBody {
    qrcode_key: String,
    #[serde(default)]
    timeout_ms: Option<u64>,
}

async fn qr_poll(State(s): State<AppState>, Json(b): Json<QrPollBody>) -> ApiResult {
    blocking(move || {
        let c = s.client();
        let t = Duration::from_millis(b.timeout_ms.unwrap_or(2000).min(10_000));
        match bili_auth::poll_qr_login(&c, &b.qrcode_key, t, Duration::from_millis(500))
            .map_err(bad)?
        {
            QrPollResult::Confirmed { cookies } => {
                let a =
                    s.0.cookies
                        .add_account(&c, cookies.clone())
                        .map_err(upstream)?;
                s.0.cookies.set_cookies(&cookies).map_err(upstream)?;
                s.emit(
                    None,
                    json!({"kind": "log", "message": format!("登录成功：{}", a.name)}),
                );
                Ok(Json(
                    json!({"status": "confirmed", "uid": a.uid, "name": a.name}),
                ))
            }
            QrPollResult::Failed { code, message } => Ok(Json(
                json!({"status": "failed", "code": code, "message": message}),
            )),
            QrPollResult::Timeout { message } => {
                Ok(Json(json!({"status": "pending", "message": message})))
            }
        }
    })
    .await
}

/// Accept either a `name=value; name2=value2` header string or a JSON cookie list.
pub fn parse_cookie_input(v: &Value) -> Vec<Cookie> {
    if let Some(s) = v.as_str() {
        let s = s.trim();
        if s.starts_with('[') {
            return serde_json::from_str::<Value>(s)
                .map(|v| parse_cookie_input(&v))
                .unwrap_or_default();
        }
        return s
            .split(';')
            .filter_map(|kv| kv.trim().split_once('='))
            .filter(|(k, _)| !k.trim().is_empty())
            .map(|(k, v)| Cookie {
                name: k.trim().into(),
                value: v.trim().into(),
            })
            .collect();
    }
    serde_json::from_value(v.clone()).unwrap_or_default()
}

async fn import_cookies(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let cookies = parse_cookie_input(b.get("cookies").unwrap_or(&Value::Null));
    if cookies.is_empty() {
        return Err(bad("未解析到任何 cookie"));
    }
    blocking(move || {
        let a =
            s.0.cookies
                .add_account(&s.client(), cookies.clone())
                .map_err(upstream)?;
        if a.uid.is_empty() || a.uid == "null" {
            return Err(bad("cookie 无效：未登录"));
        }
        s.0.cookies.set_cookies(&cookies).map_err(upstream)?;
        s.emit(
            None,
            json!({"kind": "log", "message": format!("已导入 cookie：{}", a.name)}),
        );
        Ok(Json(json!({"uid": a.uid, "name": a.name})))
    })
    .await
}

async fn set_phone(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let p = b["phone"].as_str().unwrap_or("").trim().to_string();
    s.0.cookies.set_phone(&p).map_err(upstream)?;
    Ok(Json(json!({"phone": p})))
}

async fn remove_account(State(s): State<AppState>, Path(uid): Path<String>) -> ApiResult {
    s.0.cookies.remove_account(&uid).map_err(bad)?;
    Ok(Json(json!({"removed": uid})))
}

// ---------------- config tab (tab/settings.py purchase-config section) ----------------
#[derive(Deserialize)]
struct ProjectQuery {
    input: String,
    #[serde(default)]
    date: Option<String>,
    /// Selected account uid; omitted falls back to the active login cookies.
    #[serde(default)]
    uid: Option<String>,
}

/// Resolves account cookies for an optional selected uid, falling back to active cookies.
fn resolve_account_cookies(
    s: &AppState,
    uid: Option<&str>,
) -> Result<(String, Vec<Cookie>), ApiError> {
    match uid {
        Some(uid) => {
            let account = s
                .0
                .cookies
                .find_by_uid(uid)
                .ok_or_else(|| bad(format!("账号不存在：{uid}")))?;
            Ok((account.name, account.cookies))
        }
        None => Ok((
            String::new(),
            s.0.cookies.get_cookies(false).unwrap_or_default(),
        )),
    }
}

async fn project_context(State(s): State<AppState>, Query(q): Query<ProjectQuery>) -> ApiResult {
    blocking(move || {
        let (account_name, cookies) = resolve_account_cookies(&s, q.uid.as_deref())?;
        let c = s.client_with_cookies(&cookies);
        let me = if q.uid.is_some() {
            account_name
        } else if cookies.is_empty() {
            "Not login".into()
        } else {
            bili_auth::fetch_username(&c, &cookies)
        };
        let phone = s.0.cookies.phone().unwrap_or_default();
        let ctx =
            bili_project::fetch_purchase_context(&c, &q.input, q.date.as_deref(), &me, &phone)
                .map_err(upstream)?;
        s.0.contexts
            .lock()
            .unwrap()
            .insert((q.uid.unwrap_or_default(), ctx.project_id), ctx.clone());
        Ok(Json(serde_json::to_value(ctx).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct GenerateBody {
    project_id: i64,
    #[serde(default)]
    uid: Option<String>,
    #[serde(flatten)]
    selection: Selection,
}

async fn generate_config(State(s): State<AppState>, Json(b): Json<GenerateBody>) -> ApiResult {
    let ctx =
        s.0.contexts
            .lock()
            .unwrap()
            .get(&(b.uid.clone().unwrap_or_default(), b.project_id))
            .cloned()
            .ok_or_else(|| bad("请先查询活动"))?;
    let (_, cookies) = resolve_account_cookies(&s, b.uid.as_deref())?;
    let cfg = bili_project::build_ticket_config(&ctx, &b.selection, &cookies).map_err(bad)?;
    let name = bili_project::config_file_name(&cfg);
    std::fs::write(
        s.0.cfg.data_dir.join("configs").join(&name),
        serde_json::to_string_pretty(&cfg).unwrap(),
    )
    .map_err(upstream)?;
    Ok(Json(
        json!({"name": name, "config": redact(&cfg), "identity": bili_project::buyer_identity_line(&cfg)}),
    ))
}

/// Never send cookies back to the browser.
fn redact(cfg: &Value) -> Value {
    let mut c = cfg.clone();
    if let Some(o) = c.as_object_mut() {
        o.remove("cookies");
    }
    c
}

fn safe_name(name: &str) -> Result<String, ApiError> {
    if name.contains('/')
        || name.contains('\\')
        || name.starts_with('.')
        || !name.ends_with(".json")
    {
        return Err(bad("非法文件名"));
    }
    Ok(name.into())
}

async fn list_configs(State(s): State<AppState>) -> ApiResult {
    let mut out = vec![];
    for e in std::fs::read_dir(s.0.cfg.data_dir.join("configs"))
        .map_err(upstream)?
        .flatten()
    {
        let name = e.file_name().to_string_lossy().to_string();
        if !name.ends_with(".json") {
            continue;
        }
        let v: Value = std::fs::read_to_string(e.path())
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        out.push(json!({"name": name, "detail": v["detail"], "sale_start": v["sale_start"], "username": v["username"], "identity": bili_project::buyer_identity_line(&v)}));
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(json!(out)))
}

fn load_config(s: &AppState, name: &str) -> Result<Value, ApiError> {
    let p = s.0.cfg.data_dir.join("configs").join(safe_name(name)?);
    let t = std::fs::read_to_string(p)
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, format!("配置不存在：{name}")))?;
    serde_json::from_str(&t).map_err(bad)
}

async fn read_config(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    Ok(Json(redact(&load_config(&s, &name)?)))
}

async fn delete_config(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    std::fs::remove_file(s.0.cfg.data_dir.join("configs").join(safe_name(&name)?))
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, "配置不存在".into()))?;
    Ok(Json(json!({"removed": name})))
}

// ---------------- tasks (merged config + go page) ----------------
#[derive(Clone, Deserialize)]
struct StartBody {
    #[serde(default)]
    configs: Vec<String>,
    #[serde(default)]
    time_start: String,
    #[serde(default)]
    interval_ms: Option<u64>,
    #[serde(default)]
    retry_limit: Option<usize>,
    #[serde(default)]
    max_rounds: Option<usize>,
    #[serde(default = "yes")]
    notify: bool,
    #[serde(default = "yes")]
    prearm: bool,
    #[serde(default)]
    use_clash_proxy: Option<bool>,
    /// New task draft fields (merged add-task modal).
    #[serde(default)]
    account_uid: Option<String>,
    #[serde(default)]
    project_input: String,
    #[serde(default)]
    date: Option<String>,
    #[serde(default)]
    project_id: Option<i64>,
    #[serde(default)]
    ticket_index: Option<usize>,
    #[serde(default)]
    buyer_indices: Option<Vec<usize>>,
    #[serde(default)]
    address_index: Option<usize>,
    #[serde(default)]
    buyer: Option<String>,
    #[serde(default)]
    tel: Option<String>,
    #[serde(default)]
    phone: Option<String>,
}
fn yes() -> bool {
    true
}

impl StartBody {
    /// Returns whether this request creates one task from a ticket selection.
    fn is_draft(&self) -> bool {
        self.project_id.is_some()
            || self.account_uid.is_some()
            || !self.project_input.trim().is_empty()
    }

    /// Extracts the ticket/buyer/address selection from a draft body.
    fn selection(&self) -> Option<Selection> {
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
struct RunParams {
    time_start: String,
    interval_ms: u64,
    retry_limit: usize,
    max_rounds: Option<usize>,
    notify: bool,
    prearm: bool,
    use_clash_proxy: bool,
}

/// Validates the optional Beijing start time (`YYYY-MM-DD HH:MM:SS`).
fn validate_start_time(time_start: &str) -> Result<(), ApiError> {
    if !time_start.is_empty()
        && bili_purchase::helpers::parse_beijing_time(time_start).is_none()
    {
        return Err(bad("时间格式错误，应为 YYYY-MM-DD HH:MM:SS"));
    }
    Ok(())
}

/// Builds the effective per-task proxy list, rejecting an empty pool.
fn effective_task_proxies(s: &AppState) -> Result<Vec<String>, ApiError> {
    let proxy_string = misc_string(s, "https_proxy");
    let include_direct = misc_bool(s, "proxyIncludeDirect");
    let proxies = build_task_proxy_list(Some(&proxy_string), include_direct);
    if proxies.is_empty() {
        return Err(bad("已关闭直连，请至少配置一个代理。"));
    }
    Ok(proxies)
}

/// Reads the configured maximum number of Clash proxy listeners (1..=64).
fn clash_proxy_max_ports(s: &AppState) -> usize {
    let value = misc_i64(s, "clashProxyMaxPorts");
    if value <= 0 {
        DEFAULT_MAX_CLASH_PROXY_PORTS
    } else {
        value.clamp(1, 64) as usize
    }
}

/// Picks a healthy Clash node listener for one account's task, normalizes any
/// stale saved Clash assignments to the capped pool, and returns the persisted
/// listener URL plus a single-item proxy list.
fn pick_clash_proxy(
    s: &AppState,
    account_uid: &str,
    exclude_task_id: Option<u64>,
    existing_url: Option<&str>,
) -> Result<(String, Vec<String>), ApiError> {
    let max_ports = clash_proxy_max_ports(s);
    let pool = s
        .0
        .clash
        .proxy_pool_with_limit(max_ports)
        .map_err(|e| bad(e.to_string()))?;
    let mut tasks = s.0.tasks.lock().unwrap();
    normalize_saved_clash_assignments(&mut tasks, &pool, max_ports, exclude_task_id);
    select_clash_proxy(
        &pool,
        &tasks,
        max_ports,
        account_uid,
        exclude_task_id,
        existing_url,
    )
    .map_err(bad)
}

/// Reassigns saved Clash tasks whose listener URLs fall outside the capped
/// pool or conflict with their account mapping. Active tasks are processed
/// first so running/queued tasks keep their existing in-cap URLs.
fn normalize_saved_clash_assignments(
    tasks: &mut BTreeMap<u64, TaskEntry>,
    pool: &[String],
    max_ports: usize,
    exclude_task_id: Option<u64>,
) {
    let capped = &pool[..pool.len().min(max_ports.max(1))];
    if capped.is_empty() {
        return;
    }
    let mut ids: Vec<u64> = tasks
        .values()
        .filter(|task| task.use_clash_proxy && Some(task.id) != exclude_task_id)
        .map(|task| task.id)
        .collect();
    ids.sort_by_key(|id| {
        let task = &tasks[id];
        let active = matches!(task.status.as_str(), "running" | "queued");
        (if active { 0 } else { 1 }, *id)
    });
    for id in ids {
        let Some(mut task) = tasks.remove(&id) else {
            continue;
        };
        if let Ok((url, _)) = select_clash_proxy(
            pool,
            tasks,
            max_ports,
            &task.account_uid,
            Some(id),
            task.clash_proxy_url.as_deref(),
        ) {
            if task.clash_proxy_url.as_deref() != Some(url.as_str()) {
                task.clash_proxy_url = Some(url);
                task.updated_at = now_ms();
            }
        }
        tasks.insert(id, task);
    }
}

/// Selects a healthy Clash listener URL within the `max_ports` cap. Accounts
/// keep a deterministic sticky listener port; when there are more accounts or
/// tasks than ports, the least-used port (preferring ones with no active task,
/// then fewer distinct accounts, then fewer total tasks, then pool order) is
/// reused. `existing_url` is retained when still healthy, in-cap, and either
/// assigned to the same account or unused by other Clash tasks.
fn select_clash_proxy(
    pool: &[String],
    tasks: &BTreeMap<u64, TaskEntry>,
    max_ports: usize,
    account_uid: &str,
    exclude_task_id: Option<u64>,
    existing_url: Option<&str>,
) -> Result<(String, Vec<String>), &'static str> {
    let capped = &pool[..pool.len().min(max_ports.max(1))];
    if capped.is_empty() {
        return Err("Clash 节点均不可用（无法连接 B 站），请检查节点或订阅");
    }
    let mut total = vec![0usize; capped.len()];
    let mut active = vec![0usize; capped.len()];
    let mut distinct_accounts: Vec<HashSet<&str>> = vec![HashSet::new(); capped.len()];
    let mut own_account_usage = vec![0usize; capped.len()];
    let account_uid = account_uid.trim();
    for task in tasks.values() {
        if !task.use_clash_proxy || Some(task.id) == exclude_task_id {
            continue;
        }
        let Some(url) = task.clash_proxy_url.as_deref() else {
            continue;
        };
        let Some(index) = capped.iter().position(|candidate| candidate == url) else {
            continue;
        };
        total[index] += 1;
        if matches!(task.status.as_str(), "running" | "queued") {
            active[index] += 1;
        }
        let task_uid = task.account_uid.trim();
        if !task_uid.is_empty() {
            distinct_accounts[index].insert(task_uid);
            if task_uid == account_uid {
                own_account_usage[index] += 1;
            }
        }
    }
    let existing_index = existing_url.and_then(|url| {
        capped
            .iter()
            .position(|candidate| candidate.as_str() == url)
    });
    if !account_uid.is_empty() {
        let max_own = own_account_usage.iter().copied().max().unwrap_or(0);
        if max_own > 0 {
            let index = existing_index
                .filter(|&index| own_account_usage[index] == max_own)
                .unwrap_or_else(|| {
                    own_account_usage
                        .iter()
                        .position(|&count| count == max_own)
                        .expect("non-zero own usage exists")
                });
            let chosen = capped[index].clone();
            return Ok((chosen.clone(), vec![chosen]));
        }
    }
    if let Some(index) = existing_index {
        if total[index] == 0 {
            let chosen = capped[index].clone();
            return Ok((chosen.clone(), vec![chosen]));
        }
    }
    let index = (0..capped.len())
        .min_by_key(|&index| {
            (
                active[index],
                distinct_accounts[index].len(),
                total[index],
                index,
            )
        })
        .expect("capped pool is non-empty");
    let chosen = capped[index].clone();
    Ok((chosen.clone(), vec![chosen]))
}

/// Resolves request interval/retry overrides against saved settings defaults.
fn resolve_run_params(s: &AppState, b: &StartBody, use_clash_proxy: bool) -> RunParams {
    RunParams {
        time_start: b.time_start.trim().to_string(),
        interval_ms: b
            .interval_ms
            .unwrap_or_else(|| misc_i64(s, "requestInterval").max(1) as u64)
            .max(1),
        retry_limit: b
            .retry_limit
            .unwrap_or_else(|| misc_i64(s, "createRetryLimit").max(1) as usize)
            .max(1),
        max_rounds: b.max_rounds,
        notify: b.notify,
        prearm: b.prearm,
        use_clash_proxy,
    }
}

/// Returns the initial task status for the configured proxy strategy.
fn initial_task_status(s: &AppState) -> &'static str {
    if misc_string(s, "proxyAssignmentStrategy") == "queue" {
        "queued"
    } else {
        "running"
    }
}

/// Snapshot of persisted runtime settings used when launching tasks.
#[derive(Clone)]
struct TaskSettings {
    batch_size: usize,
    rate_limit_delay_ms: u64,
    refresh_interval_min_count: i64,
    refresh_interval_max_count: i64,
    proxy_failure_threshold: u32,
    proxy_cooldown_seconds: f64,
    h2_connections_per_source_ip: usize,
    fanout: bool,
    use_local_time: bool,
}

impl TaskSettings {
    /// Reads the task runtime settings from the persisted `config.json` store.
    fn load(s: &AppState) -> Self {
        Self {
            batch_size: misc_i64(s, "createRequestBatchSize").max(1) as usize,
            rate_limit_delay_ms: misc_i64(s, "rateLimitDelayMs").max(0) as u64,
            refresh_interval_min_count: misc_i64(s, "refreshIntervalMinCount").max(0),
            refresh_interval_max_count: misc_i64(s, "refreshIntervalMaxCount").max(0),
            proxy_failure_threshold: misc_i64(s, "proxyMaxConsecutiveFailures").max(1) as u32,
            proxy_cooldown_seconds: misc_i64(s, "proxyCooldownSeconds").max(1) as f64,
            h2_connections_per_source_ip: misc_i64(s, "h2ConnectionsPerSourceIp").max(1) as usize,
            fanout: misc_string(s, "proxyAssignmentStrategy") == "local_fanout",
            use_local_time: misc_bool(s, "useLocalTime"),
        }
    }

    /// Builds per-task buy options from resolved run parameters and settings.
    fn buy_options(
        &self,
        p: &RunParams,
        limiter: Arc<SharedLimiter>,
        gap: Duration,
    ) -> BuyOptions {
        BuyOptions {
            time_start: p.time_start.clone(),
            retry_limit: p.retry_limit,
            batch_size: self.batch_size,
            request_interval: gap,
            rate_limit_delay: Duration::from_millis(self.rate_limit_delay_ms),
            min_request_gap: gap,
            limiter: Some(limiter),
            max_rounds: p.max_rounds,
            prearm: p.prearm,
            refresh_interval_min_count: self.refresh_interval_min_count,
            refresh_interval_max_count: self.refresh_interval_max_count,
            create_request_proxy_strategy: if self.fanout {
                "local_fanout".to_string()
            } else {
                "standard".to_string()
            },
            h2_connections_per_source_ip: self.h2_connections_per_source_ip,
            ..Default::default()
        }
    }
}

/// Builds a blocking HTTP client for one task with its proxy list and options.
fn build_task_client(
    s: &AppState,
    settings: &TaskSettings,
    proxies: &[String],
) -> Result<BiliClient, String> {
    let proxy_string = if proxies.is_empty() {
        "none".to_string()
    } else {
        proxies.join(",")
    };
    let pool = if settings.fanout {
        Some(proxies.to_vec())
    } else {
        None
    };
    let options = bili_http::BiliClientOptions {
        proxy: proxy_string,
        proxy_failure_threshold: settings.proxy_failure_threshold,
        proxy_cooldown_seconds: settings.proxy_cooldown_seconds,
        h2_client_factory: if settings.fanout {
            Some(bili_http::local_fanout_h2_factory())
        } else {
            None
        },
        h2_client_options: bili_http::H2ClientOptions {
            proxy_pool: pool,
            connections_per_source_ip: settings.h2_connections_per_source_ip,
            ..Default::default()
        },
        ..Default::default()
    };
    BiliClient::with_options(s.0.cfg.endpoints.clone(), options).map_err(|e| e.to_string())
}

/// Splits the effective proxy pool across tasks round-robin (balanced mode).
fn split_task_proxies(proxies: &[String], task_num: usize) -> Vec<Vec<String>> {
    let mut assigned: Vec<Vec<String>> = vec![Vec::new(); task_num];
    if task_num == 0 {
        return assigned;
    }
    for (i, proxy) in proxies.iter().enumerate() {
        assigned[i % task_num].push(proxy.clone());
    }
    assigned
}

/// JSON representation returned by task list/create/update endpoints.
fn task_card(t: &TaskEntry) -> Value {
    serde_json::to_value(t).unwrap()
}

/// Returns whether `flag` is still the active run flag stored for `t`.
fn is_active_run(t: &TaskEntry, flag: &Arc<AtomicBool>) -> bool {
    t.running
        .as_ref()
        .is_some_and(|stored| Arc::ptr_eq(stored, flag))
}

/// Inserts a new task entry into the task map and returns it with its stop flag.
fn register_task_entry(
    s: &AppState,
    mut entry: TaskEntry,
    status: &str,
) -> (TaskEntry, Arc<AtomicBool>) {
    let id = s.0.task_seq.fetch_add(1, Ordering::SeqCst) + 1;
    let running = Arc::new(AtomicBool::new(true));
    entry.id = id;
    entry.status = status.to_string();
    entry.result = None;
    entry.running = Some(running.clone());
    s.0.tasks.lock().unwrap().insert(id, entry.clone());
    (entry, running)
}

/// Returns an available config filename, suffixing `_2`, `_3` on collisions.
fn unique_config_file_name(dir: &StdPath, base: &str) -> String {
    if !dir.join(base).exists() {
        return base.to_string();
    }
    let stem = base.strip_suffix(".json").unwrap_or(base);
    for i in 2u64.. {
        let candidate = format!("{stem}_{i}.json");
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// Writes a newly generated config under a unique filename.
fn write_new_config(s: &AppState, cfg: &Value) -> std::io::Result<String> {
    let dir = s.0.cfg.data_dir.join("configs");
    std::fs::create_dir_all(&dir)?;
    let name = unique_config_file_name(&dir, &bili_project::config_file_name(cfg));
    std::fs::write(dir.join(&name), serde_json::to_string_pretty(cfg).unwrap())?;
    Ok(name)
}

/// Builds a persisted task record from a legacy uploaded/generated config.
fn legacy_task_record(name: &str, cfg: &Value, params: &RunParams) -> TaskEntry {
    let text = |k: &str| cfg.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let project_id = cfg["project_id"].as_i64().unwrap_or(0);
    let detail = text("detail");
    let now = now_ms();
    TaskEntry {
        id: 0,
        name: name.to_string(),
        account_uid: String::new(),
        account_name: text("username"),
        project_input: if project_id > 0 {
            project_id.to_string()
        } else {
            String::new()
        },
        date: None,
        project_id,
        project_url: if project_id > 0 {
            format!("https://show.bilibili.com/platform/detail.html?id={project_id}")
        } else {
            String::new()
        },
        project_name: if detail.is_empty() {
            name.to_string()
        } else {
            detail.clone()
        },
        ticket_display: detail,
        sale_start: text("sale_start"),
        ticket_index: 0,
        buyer_indices: vec![],
        address_index: 0,
        buyer: text("buyer"),
        tel: text("tel"),
        time_start: params.time_start.clone(),
        interval_ms: params.interval_ms,
        retry_limit: params.retry_limit,
        max_rounds: params.max_rounds,
        notify: params.notify,
        prearm: params.prearm,
        use_clash_proxy: false,
        clash_proxy_url: None,
        created_at: now,
        updated_at: now,
        status: String::new(),
        result: None,
        running: None,
    }
}

/// Spawns task runner threads using the configured proxy assignment strategy.
fn spawn_task_runs(
    s: &AppState,
    items: Vec<(u64, String, Value, Arc<AtomicBool>)>,
    params: &RunParams,
    settings: &TaskSettings,
    task_proxies: &[String],
) {
    let strategy = misc_string(s, "proxyAssignmentStrategy");
    let gap = Duration::from_millis(params.interval_ms.max(1));
    let limiter = SharedLimiter::every(gap); // one bucket across accounts started together

    if strategy == "queue" {
        let queue_limit = misc_i64(s, "queueConcurrencyLimit");
        let mut worker_count = task_proxies.len();
        if queue_limit > 0 {
            worker_count = worker_count.min(queue_limit as usize);
        }
        worker_count = worker_count.min(items.len()).max(1);
        let pending: VecDeque<(u64, String, Value, Arc<AtomicBool>)> =
            items.into_iter().collect();
        let pending = std::sync::Arc::new(Mutex::new(pending));
        let opts_base = settings.buy_options(params, limiter.clone(), gap);
        let notify = params.notify;
        for worker_idx in 0..worker_count {
            let slot_proxy = vec![task_proxies[worker_idx % task_proxies.len()].clone()];
            let pending = pending.clone();
            let st = s.clone();
            let opts = opts_base.clone();
            let settings = settings.clone();
            let limiter = limiter.clone();
            std::thread::spawn(move || loop {
                let next = pending.lock().unwrap().pop_front();
                let Some((id, name, cfg, running)) = next else {
                    return;
                };
                let outcome = {
                    let mut tasks = st.0.tasks.lock().unwrap();
                    match tasks.get_mut(&id) {
                        Some(t) if is_active_run(t, &running) => {
                            if running.load(Ordering::SeqCst) {
                                t.status = "running".into();
                                Some(true)
                            } else {
                                t.status = "stopped".into();
                                t.result = Some(json!({"message": "已停止"}));
                                Some(false)
                            }
                        }
                        _ => None,
                    }
                };
                match outcome {
                    None => continue,
                    Some(false) => {
                        let _ = persist_tasks(&st);
                        st.emit(
                            Some(id),
                            json!({"kind": "task_end", "status": "stopped", "message": "任务结束：stopped"}),
                        );
                        continue;
                    }
                    Some(true) => {}
                }
                let mut worker_opts = opts.clone();
                worker_opts.limiter = Some(limiter.clone());
                run_task(
                    st.clone(),
                    id,
                    name,
                    cfg,
                    worker_opts,
                    running,
                    notify,
                    settings.clone(),
                    slot_proxy.clone(),
                );
            });
        }
        return;
    }

    if strategy == "local_fanout" {
        for (id, name, cfg, running) in items {
            let opts = settings.buy_options(params, limiter.clone(), gap);
            let st = s.clone();
            let notify = params.notify;
            let settings = settings.clone();
            let proxies = task_proxies.to_vec();
            std::thread::spawn(move || {
                run_task(st, id, name, cfg, opts, running, notify, settings, proxies)
            });
        }
        return;
    }

    let assigned = split_task_proxies(task_proxies, items.len());
    for ((id, name, cfg, running), proxies) in items.into_iter().zip(assigned) {
        let opts = settings.buy_options(params, limiter.clone(), gap);
        let st = s.clone();
        let notify = params.notify;
        let settings = settings.clone();
        std::thread::spawn(move || {
            run_task(st, id, name, cfg, opts, running, notify, settings, proxies)
        });
    }
}

/// Returns an error when a self-update is in progress and tasks cannot be started.
fn ensure_not_updating(s: &AppState) -> Result<(), ApiError> {
    if s.0.update_in_progress.load(Ordering::SeqCst) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "正在进行本地更新，请等待更新完成后再启动任务。".into(),
        ));
    }
    Ok(())
}

/// Creates a persisted task from the add/edit modal draft, writes its config, and starts it.
async fn create_draft_task(s: AppState, b: StartBody) -> ApiResult {
    validate_start_time(&b.time_start)?;
    let selection = b
        .selection()
        .ok_or_else(|| bad("请先查询活动并选择票档、购票人和收货地址"))?;
    let uid = b
        .account_uid
        .clone()
        .ok_or_else(|| bad("请选择抢票账号"))?;
    let account = s
        .0
        .cookies
        .find_by_uid(&uid)
        .ok_or_else(|| bad(format!("账号不存在：{uid}")))?;
    let project_id = b.project_id.ok_or_else(|| bad("请先查询活动"))?;
    let ctx = s
        .0
        .contexts
        .lock()
        .unwrap()
        .get(&(uid.clone(), project_id))
        .cloned()
        .ok_or_else(|| bad("请先查询活动"))?;
    let params = resolve_run_params(&s, &b, b.use_clash_proxy.unwrap_or(false));
    let clash_guard = if params.use_clash_proxy {
        Some(s.0.clash_assign.lock().await)
    } else {
        None
    };
    let (clash_proxy_url, task_proxies) = if params.use_clash_proxy {
        let s_for_clash = s.clone();
        let uid_for_clash = uid.clone();
        let (url, proxies) =
            blocking(move || pick_clash_proxy(&s_for_clash, &uid_for_clash, None, None)).await?;
        (Some(url), proxies)
    } else {
        (None, effective_task_proxies(&s)?)
    };
    let cfg = bili_project::build_ticket_config(&ctx, &selection, &account.cookies).map_err(bad)?;
    let ticket = ctx
        .ticket_options
        .get(selection.ticket_index)
        .cloned()
        .unwrap_or(Value::Null);
    let name = write_new_config(&s, &cfg).map_err(upstream)?;
    let now = now_ms();
    let record = TaskEntry {
        id: 0,
        name,
        account_uid: uid,
        account_name: account.name,
        project_input: if b.project_input.trim().is_empty() {
            ctx.project_url.clone()
        } else {
            b.project_input.trim().to_string()
        },
        date: b.date,
        project_id: ctx.project_id,
        project_url: ctx.project_url,
        project_name: ctx.project_name,
        ticket_display: ticket["display"].as_str().unwrap_or("").to_string(),
        sale_start: cfg["sale_start"].as_str().unwrap_or("").to_string(),
        ticket_index: selection.ticket_index,
        buyer_indices: selection.buyer_indices,
        address_index: selection.address_index,
        buyer: selection.buyer.trim().to_string(),
        tel: selection.tel.trim().to_string(),
        time_start: params.time_start.clone(),
        interval_ms: params.interval_ms,
        retry_limit: params.retry_limit,
        max_rounds: params.max_rounds,
        notify: params.notify,
        prearm: params.prearm,
        use_clash_proxy: params.use_clash_proxy,
        clash_proxy_url,
        created_at: now,
        updated_at: now,
        status: String::new(),
        result: None,
        running: None,
    };
    let status = initial_task_status(&s);
    let (entry, running) = register_task_entry(&s, record, status);
    drop(clash_guard);
    persist_tasks(&s).map_err(upstream)?;
    let settings = TaskSettings::load(&s);
    spawn_task_runs(
        &s,
        vec![(entry.id, entry.name.clone(), cfg, running)],
        &params,
        &settings,
        &task_proxies,
    );
    Ok(Json(json!({"task_ids": [entry.id], "task": task_card(&entry)})))
}

/// Legacy batch start from saved config filenames; also persists each task card.
async fn start_tasks(State(s): State<AppState>, Json(b): Json<StartBody>) -> ApiResult {
    ensure_not_updating(&s)?;
    if b.is_draft() {
        return create_draft_task(s, b).await;
    }
    if b.configs.is_empty() {
        return Err(bad("请至少选择一个配置"));
    }
    let configs: Vec<(String, Value)> = b
        .configs
        .iter()
        .map(|n| load_config(&s, n).map(|c| (n.clone(), c)))
        .collect::<Result<_, _>>()?;
    validate_start_time(&b.time_start)?;
    let task_proxies = effective_task_proxies(&s)?;
    let settings = TaskSettings::load(&s);
    let params = resolve_run_params(&s, &b, false);
    let status = initial_task_status(&s);
    let mut ids = vec![];
    let mut items = vec![];
    for (name, cfg) in configs {
        let record = legacy_task_record(&name, &cfg, &params);
        let (entry, running) = register_task_entry(&s, record, status);
        ids.push(entry.id);
        items.push((entry.id, entry.name.clone(), cfg, running));
    }
    persist_tasks(&s).map_err(upstream)?;
    spawn_task_runs(&s, items, &params, &settings, &task_proxies);
    Ok(Json(json!({"task_ids": ids})))
}

/// Updates a saved task: stops any active run, regenerates its config and resets it to idle.
async fn update_task(
    State(s): State<AppState>,
    Path(id): Path<u64>,
    Json(b): Json<StartBody>,
) -> ApiResult {
    let existing = s
        .0
        .tasks
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    validate_start_time(&b.time_start)?;
    let selection = b
        .selection()
        .ok_or_else(|| bad("请先查询活动并选择票档、购票人和收货地址"))?;
    let uid = b
        .account_uid
        .clone()
        .ok_or_else(|| bad("请选择抢票账号"))?;
    let account = s
        .0
        .cookies
        .find_by_uid(&uid)
        .ok_or_else(|| bad(format!("账号不存在：{uid}")))?;
    let project_id = b.project_id.ok_or_else(|| bad("请先查询活动"))?;
    let ctx = s
        .0
        .contexts
        .lock()
        .unwrap()
        .get(&(uid.clone(), project_id))
        .cloned()
        .ok_or_else(|| bad("请先查询活动"))?;
    let cfg = bili_project::build_ticket_config(&ctx, &selection, &account.cookies).map_err(bad)?;
    let ticket = ctx
        .ticket_options
        .get(selection.ticket_index)
        .cloned()
        .unwrap_or(Value::Null);
    let params = resolve_run_params(&s, &b, b.use_clash_proxy.unwrap_or(existing.use_clash_proxy));
    let clash_guard = if params.use_clash_proxy {
        Some(s.0.clash_assign.lock().await)
    } else {
        None
    };
    let clash_proxy_url = if params.use_clash_proxy {
        let s_for_clash = s.clone();
        let uid_for_clash = uid.clone();
        let existing_url = existing.clash_proxy_url.clone();
        let (url, _) = blocking(move || {
            pick_clash_proxy(
                &s_for_clash,
                &uid_for_clash,
                Some(id),
                existing_url.as_deref(),
            )
        })
        .await?;
        Some(url)
    } else {
        None
    };
    let dir = s.0.cfg.data_dir.join("configs");
    std::fs::create_dir_all(&dir).map_err(upstream)?;
    let base = bili_project::config_file_name(&cfg);
    let name = if base == existing.name {
        std::fs::write(dir.join(&base), serde_json::to_string_pretty(&cfg).unwrap())
            .map_err(upstream)?;
        base
    } else {
        let new_name = unique_config_file_name(&dir, &base);
        std::fs::write(
            dir.join(&new_name),
            serde_json::to_string_pretty(&cfg).unwrap(),
        )
        .map_err(upstream)?;
        let old_shared = s
            .0
            .tasks
            .lock()
            .unwrap()
            .iter()
            .any(|(tid, t)| *tid != id && t.name == existing.name);
        if !old_shared && safe_name(&existing.name).is_ok() {
            let _ = std::fs::remove_file(dir.join(&existing.name));
        }
        new_name
    };
    let updated = {
        let mut tasks = s.0.tasks.lock().unwrap();
        let t = tasks
            .get_mut(&id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
        t.name = name;
        t.account_uid = uid;
        t.account_name = account.name;
        t.project_input = if b.project_input.trim().is_empty() {
            ctx.project_url.clone()
        } else {
            b.project_input.trim().to_string()
        };
        t.date = b.date;
        t.project_id = ctx.project_id;
        t.project_url = ctx.project_url;
        t.project_name = ctx.project_name;
        t.ticket_display = ticket["display"].as_str().unwrap_or("").to_string();
        t.sale_start = cfg["sale_start"].as_str().unwrap_or("").to_string();
        t.ticket_index = selection.ticket_index;
        t.buyer_indices = selection.buyer_indices;
        t.address_index = selection.address_index;
        t.buyer = selection.buyer.trim().to_string();
        t.tel = selection.tel.trim().to_string();
        t.time_start = params.time_start.clone();
        t.interval_ms = params.interval_ms;
        t.retry_limit = params.retry_limit;
        t.max_rounds = params.max_rounds;
        t.notify = params.notify;
        t.prearm = params.prearm;
        if let Some(old) = t.running.take() {
            old.store(false, Ordering::SeqCst);
        }
        t.use_clash_proxy = params.use_clash_proxy;
        t.clash_proxy_url = clash_proxy_url;
        t.status = "idle".into();
        t.result = None;
        t.updated_at = now_ms();
        t.clone()
    };
    drop(clash_guard);
    persist_tasks(&s).map_err(upstream)?;
    Ok(Json(task_card(&updated)))
}

/// Starts an existing saved task again with its stored config and parameters.
async fn start_task(State(s): State<AppState>, Path(id): Path<u64>) -> ApiResult {
    ensure_not_updating(&s)?;
    let existing = s
        .0
        .tasks
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    if existing.status == "running" || existing.status == "queued" {
        return Err(bad("任务正在运行"));
    }
    let cfg = load_config(&s, &existing.name)?;
    validate_start_time(&existing.time_start)?;
    let clash_guard = if existing.use_clash_proxy {
        Some(s.0.clash_assign.lock().await)
    } else {
        None
    };
    let (clash_proxy_url, task_proxies) = if existing.use_clash_proxy {
        let s_for_clash = s.clone();
        let uid_for_clash = existing.account_uid.clone();
        let existing_url = existing.clash_proxy_url.clone();
        let (url, proxies) = blocking(move || {
            pick_clash_proxy(
                &s_for_clash,
                &uid_for_clash,
                Some(id),
                existing_url.as_deref(),
            )
        })
        .await?;
        (Some(url), proxies)
    } else {
        (None, effective_task_proxies(&s)?)
    };
    let params = RunParams {
        time_start: existing.time_start.clone(),
        interval_ms: existing.interval_ms.max(1),
        retry_limit: existing.retry_limit.max(1),
        max_rounds: existing.max_rounds,
        notify: existing.notify,
        prearm: existing.prearm,
        use_clash_proxy: existing.use_clash_proxy,
    };
    let status = initial_task_status(&s);
    let running = Arc::new(AtomicBool::new(true));
    let updated = {
        let mut tasks = s.0.tasks.lock().unwrap();
        let t = tasks
            .get_mut(&id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
        t.status = status.into();
        t.result = None;
        t.clash_proxy_url = clash_proxy_url;
        t.running = Some(running.clone());
        t.updated_at = now_ms();
        t.clone()
    };
    drop(clash_guard);
    persist_tasks(&s).map_err(upstream)?;
    let settings = TaskSettings::load(&s);
    spawn_task_runs(
        &s,
        vec![(id, updated.name.clone(), cfg, running)],
        &params,
        &settings,
        &task_proxies,
    );
    Ok(Json(task_card(&updated)))
}

/// Stops a task and removes its persisted card and generated config file.
async fn delete_task(State(s): State<AppState>, Path(id): Path<u64>) -> ApiResult {
    let removed = s
        .0
        .tasks
        .lock()
        .unwrap()
        .remove(&id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    if let Some(running) = &removed.running {
        running.store(false, Ordering::SeqCst);
    }
    let still_used = s
        .0
        .tasks
        .lock()
        .unwrap()
        .values()
        .any(|t| t.name == removed.name);
    if !still_used && safe_name(&removed.name).is_ok() {
        let _ = std::fs::remove_file(s.0.cfg.data_dir.join("configs").join(&removed.name));
    }
    persist_tasks(&s).map_err(upstream)?;
    Ok(Json(json!({"removed": id})))
}

/// Returns the full saved config (including cookies) for explicit browser export.
async fn task_config(State(s): State<AppState>, Path(id): Path<u64>) -> ApiResult {
    let name = s
        .0
        .tasks
        .lock()
        .unwrap()
        .get(&id)
        .map(|t| t.name.clone())
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    Ok(Json(load_config(&s, &name)?))
}

#[allow(clippy::too_many_arguments)]
fn run_task(
    s: AppState,
    id: u64,
    name: String,
    cfg: Value,
    opts: BuyOptions,
    running: Arc<AtomicBool>,
    notify: bool,
    settings: TaskSettings,
    proxies: Vec<String>,
) {
    s.emit(
        Some(id),
        json!({"kind": "log", "message": format!("开始任务：{name}")}),
    );
    let run_flag = running.clone();
    let client = match build_task_client(&s, &settings, &proxies) {
        Ok(client) => client,
        Err(e) => {
            let current = {
                let mut tasks = s.0.tasks.lock().unwrap();
                match tasks.get_mut(&id) {
                    Some(t) if is_active_run(t, &run_flag) => {
                        t.status = "failed".into();
                        t.result = Some(json!({"message": e}));
                        true
                    }
                    _ => false,
                }
            };
            if !current {
                return;
            }
            let _ = persist_tasks(&s);
            s.emit(
                Some(id),
                json!({"kind": "task_end", "status": "failed", "message": format!("任务结束：failed")}),
            );
            return;
        }
    };
    let mut time = s.0.time.lock().unwrap().clone();
    if !settings.use_local_time && !time.ntp_servers.is_empty() {
        time.sync_time(Some(&client));
        s.emit(Some(id), json!({"kind": "log", "message": format!("时间同步：{} offset={:.3}s", time.time_source, time.timeoffset)}));
    }
    let wait = TimeUtilClock::new(&time);
    let result = Buyer::new(
        &client,
        cfg,
        opts,
        Box::new(|| time.current_time_ms()),
        &wait,
    )
    .and_then(|mut buyer| {
        buyer.running = running;
        let mut out =
            |e: bili_purchase::flow::BuyEvent| s.emit(Some(id), serde_json::to_value(&e).unwrap());
        if buyer.opts.prearm {
            buyer.prearm(&mut out)?;
        }
        buyer.run(&mut out)
    });
    let (status, summary) = match &result {
        Ok(BuyOutcome::Success {
            order_id, payment, ..
        }) => ("success", json!({"order_id": order_id, "payment": payment})),
        Ok(BuyOutcome::Terminal {
            err,
            message,
            payment,
        }) => (
            if bili_purchase::helpers::create_order_terminal_rule(*err).map(|r| r.status)
                == Some("completed")
            {
                "completed"
            } else {
                "failed"
            },
            json!({"err": err, "message": message, "payment": payment}),
        ),
        Ok(BuyOutcome::PageGateTimeout) => ("failed", json!({"message": "页面开放检测超时"})),
        Ok(BuyOutcome::Stopped) => ("stopped", json!({"message": "已停止"})),
        Ok(BuyOutcome::RoundsExhausted) => ("failed", json!({"message": "重试轮次已用完"})),
        Err(e) => ("failed", json!({"message": e})),
    };
    let current = {
        let mut tasks = s.0.tasks.lock().unwrap();
        match tasks.get_mut(&id) {
            Some(t) if is_active_run(t, &run_flag) => {
                t.status = status.into();
                t.result = Some(summary.clone());
                true
            }
            _ => false,
        }
    };
    if !current {
        return;
    }
    let _ = persist_tasks(&s);
    s.emit(Some(id), json!({"kind": "task_end", "status": status, "result": summary, "message": format!("任务结束：{status}")}));
    if notify && status == "success" {
        let m =
            NotifierManager::from_config(&notifier_config(&s), s.0.cfg.notify_endpoints.clone());
        let res = m.send_all_sync("抢票成功", &format!("{name} 抢票成功，请尽快支付"), 2, 0.5);
        if !res.is_empty() {
            s.emit(
                Some(id),
                json!({"kind": "log", "message": format!("推送结果：{res:?}")}),
            );
        }
    }
}

async fn list_tasks(State(s): State<AppState>) -> ApiResult {
    let t = s.0.tasks.lock().unwrap();
    Ok(Json(Value::Array(
        t.values().map(task_card).collect(),
    )))
}

async fn stop_task(State(s): State<AppState>, Path(id): Path<u64>) -> ApiResult {
    let t = s.0.tasks.lock().unwrap();
    let t = t
        .get(&id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    if let Some(running) = &t.running {
        running.store(false, Ordering::SeqCst);
    }
    Ok(Json(json!({"id": id, "stopping": true})))
}

// ---------------- log tab (tab/log.py) ----------------
#[derive(Deserialize)]
struct LogQuery {
    #[serde(default)]
    task: Option<u64>,
    #[serde(default)]
    after: Option<u64>,
}

fn matches(ev: &Value, q: &LogQuery) -> bool {
    q.task.map_or(true, |t| ev["task_id"] == json!(t))
        && q.after
            .map_or(true, |a| ev["seq"].as_u64().unwrap_or(0) > a)
}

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
    headers: axum::http::HeaderMap,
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

// ---------------- settings tab (notify + proxy + buy runtime) ----------------
/// Settings keys are the `NotifierConfig` db keys (camelCase, same as the Python app).
fn setting_keys() -> Vec<String> {
    serde_json::to_value(NotifierConfig::default())
        .unwrap()
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect()
}

/// Additional persisted runtime/proxy settings (camelCase db keys mirrored
/// from the Python app's `ConfigDB` / `BuyConfig`).
const MISC_DEFAULTS: &[(&str, &str)] = &[
    ("https_proxy", ""),
    ("proxyApiUrl", ""),
    ("proxyApiProtocol", "auto"),
    ("proxyAssignmentStrategy", "balanced"),
    ("proxyIncludeDirect", "true"),
    ("clashProxyMaxPorts", "3"),
    ("queueConcurrencyLimit", "0"),
    ("h2ConnectionsPerSourceIp", "3"),
    ("createRequestProxyStrategy", "standard"),
    ("proxyMaxConsecutiveFailures", "10"),
    ("proxyCooldownSeconds", "60"),
    ("proxyBackoffMaxSeconds", "240"),
    ("refreshIntervalMinCount", "10"),
    ("refreshIntervalMaxCount", "30"),
    ("requestInterval", "1000"),
    ("createRetryLimit", "20"),
    ("createRequestBatchSize", "1"),
    ("rateLimitDelayMs", "300"),
    ("buyPageCheckBeforeSeconds", "5"),
    ("buyPageTimeoutSeconds", "60"),
    ("showQrcode", "true"),
    ("autoOpenPaymentUrl", "false"),
    ("useLocalToken", "false"),
    ("waitForBuyButton", "false"),
    ("buyPageUrl", ""),
    ("logLevel", "standard"),
    ("useLocalTime", "false"),
    ("startDelayMs", "0"),
];

/// Parses one misc default literal into its JSON value.
fn misc_default_value(raw: &str) -> Value {
    match raw {
        "true" => json!(true),
        "false" => json!(false),
        _ => match raw.parse::<i64>() {
            Ok(n) => json!(n),
            Err(_) => json!(raw),
        },
    }
}

/// Returns whether a key belongs to the notifier settings.
fn is_notify_key(key: &str) -> bool {
    setting_keys().iter().any(|k| k == key)
}

/// Returns whether a key belongs to the misc/proxy runtime settings.
fn is_misc_key(key: &str) -> bool {
    MISC_DEFAULTS.iter().any(|(k, _)| *k == key)
}

/// Splits a multiline/comma-separated proxy input into trimmed entries.
fn split_proxy_lines(text: &str) -> Vec<String> {
    text.split(|c| c == '\n' || c == '\r' || c == ',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Normalizes proxy text to the comma-separated persisted form.
fn normalize_proxy_text(text: &str) -> String {
    split_proxy_lines(text).join(",")
}

/// Normalizes the UI protocol choice (`auto` / `http` / `socks5`).
fn normalize_protocol_choice(value: &str) -> String {
    match value.trim().to_lowercase().as_str() {
        "http" => "http".to_string(),
        "socks" | "socks5" => "socks5".to_string(),
        _ => "auto".to_string(),
    }
}

/// Validates and normalizes one misc setting value before persistence.
fn validate_misc_setting(key: &str, value: &Value) -> Result<Value, ApiError> {
    let string_value = || -> Result<String, ApiError> {
        value
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| bad(format!("设置格式错误：{key} 需要字符串")))
    };
    let bool_value = || -> Result<bool, ApiError> {
        value
            .as_bool()
            .ok_or_else(|| bad(format!("设置格式错误：{key} 需要布尔值")))
    };
    let int_value = || -> Result<i64, ApiError> {
        value
            .as_i64()
            .ok_or_else(|| bad(format!("设置格式错误：{key} 需要整数")))
    };
    match key {
        "https_proxy" => Ok(json!(normalize_proxy_text(&string_value()?))),
        "proxyApiUrl" => Ok(json!(string_value()?.trim())),
        "proxyApiProtocol" => Ok(json!(normalize_protocol_choice(&string_value()?))),
        "proxyAssignmentStrategy" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "balanced" | "queue" | "local_fanout") {
                lowered
            } else {
                "balanced".to_string()
            };
            Ok(json!(normalized))
        }
        "createRequestProxyStrategy" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "standard" | "local_fanout") {
                lowered
            } else {
                "standard".to_string()
            };
            Ok(json!(normalized))
        }
        "buyPageUrl" => Ok(json!(string_value()?.trim())),
        "logLevel" => {
            let lowered = string_value()?.trim().to_lowercase();
            let normalized = if matches!(lowered.as_str(), "simple" | "standard" | "debug") {
                lowered
            } else {
                "standard".to_string()
            };
            Ok(json!(normalized))
        }
        "proxyIncludeDirect" | "showQrcode" | "autoOpenPaymentUrl" | "useLocalToken"
        | "waitForBuyButton" | "useLocalTime" => Ok(json!(bool_value()?)),
        "queueConcurrencyLimit" | "rateLimitDelayMs" | "buyPageCheckBeforeSeconds"
        | "startDelayMs" => Ok(json!(int_value()?.max(0))),
        "refreshIntervalMinCount" | "refreshIntervalMaxCount" => Ok(json!(int_value()?.max(0))),
        "h2ConnectionsPerSourceIp" | "proxyMaxConsecutiveFailures" | "proxyCooldownSeconds"
        | "proxyBackoffMaxSeconds" | "requestInterval" | "createRetryLimit"
        | "createRequestBatchSize" | "buyPageTimeoutSeconds" => Ok(json!(int_value()?.max(1))),
        "clashProxyMaxPorts" => Ok(json!(int_value()?.clamp(1, 64))),
        _ => Err(bad(format!("未知设置项：{key}"))),
    }
}

/// Reads a stored string setting, falling back to `MISC_DEFAULTS`.
fn misc_string(s: &AppState, key: &str) -> String {
    s.0.settings
        .get(key)
        .and_then(|v| v.as_str().map(str::to_string))
        .or_else(|| {
            MISC_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| (*v).to_string())
        })
        .unwrap_or_default()
}

/// Reads a stored integer setting, falling back to `MISC_DEFAULTS`.
fn misc_i64(s: &AppState, key: &str) -> i64 {
    s.0.settings
        .get(key)
        .and_then(|v| v.as_i64())
        .or_else(|| {
            MISC_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .and_then(|(_, v)| v.parse::<i64>().ok())
        })
        .unwrap_or_default()
}

/// Reads a stored boolean setting, falling back to `MISC_DEFAULTS`.
fn misc_bool(s: &AppState, key: &str) -> bool {
    s.0.settings
        .get(key)
        .and_then(|v| v.as_bool())
        .or_else(|| {
            MISC_DEFAULTS
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| *v == "true")
        })
        .unwrap_or(false)
}

/// Builds the full persisted settings document (notify defaults + misc keys).
fn current_settings(s: &AppState) -> Value {
    let mut v = serde_json::to_value(notifier_config(s)).unwrap();
    for (k, raw) in MISC_DEFAULTS {
        let val = if let Some(stored) = s.0.settings.get(k) {
            stored
        } else {
            misc_default_value(raw)
        };
        v[*k] = val;
    }
    v
}

fn notifier_config(s: &AppState) -> NotifierConfig {
    let mut v = serde_json::to_value(NotifierConfig::default()).unwrap();
    for k in setting_keys() {
        if let Some(x) = s.0.settings.get(&k) {
            v[&k] = x;
        }
    }
    serde_json::from_value(v).unwrap_or_default()
}

async fn get_settings(State(s): State<AppState>) -> ApiResult {
    Ok(Json(current_settings(&s)))
}

async fn put_settings(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let incoming = b.as_object().ok_or_else(|| bad("需要 JSON 对象"))?;
    let mut merged_notify = serde_json::to_value(notifier_config(&s)).unwrap();
    let mut misc_updates: Vec<(String, Value)> = Vec::new();
    for (k, v) in incoming {
        if is_notify_key(k) {
            merged_notify[k] = v.clone();
        } else if is_misc_key(k) {
            misc_updates.push((k.clone(), validate_misc_setting(k, v)?));
        } else {
            return Err(bad(format!("未知设置项：{k}")));
        }
    }
    let parsed: NotifierConfig =
        serde_json::from_value(merged_notify).map_err(|e| bad(format!("设置格式错误：{e}")))?;
    let notify_value = serde_json::to_value(&parsed).unwrap();
    for k in setting_keys() {
        s.0.settings.insert(&k, notify_value[&k].clone()).map_err(upstream)?;
    }
    for (k, v) in misc_updates {
        s.0.settings.insert(&k, v).map_err(upstream)?;
    }
    Ok(Json(current_settings(&s)))
}

/// Parses an optional JSON request body, treating an empty body as null.
fn parse_optional_json_body(body: &[u8]) -> Result<Value, ApiError> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(body).map_err(|e| bad(format!("请求体格式错误：{e}")))
}

/// Extracts proxy input from a JSON request body, supporting strings and arrays.
fn proxy_input_from_body(b: &Value, fallback: &str) -> String {
    for key in ["proxies", "proxy", "proxy_string", "proxyString"] {
        if let Some(v) = b.get(key) {
            if let Some(text) = v.as_str() {
                if !text.trim().is_empty() {
                    return normalize_proxy_text(text);
                }
            } else if let Some(items) = v.as_array() {
                let joined = items
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                if !joined.trim().is_empty() {
                    return normalize_proxy_text(&joined);
                }
            }
        }
    }
    normalize_proxy_text(fallback)
}

async fn proxy_test(State(s): State<AppState>, body: axum::body::Bytes) -> ApiResult {
    let b = parse_optional_json_body(&body)?;
    blocking(move || {
        let stored_proxy = misc_string(&s, "https_proxy");
        let mut proxy_string = proxy_input_from_body(&b, &stored_proxy);
        if proxy_string.trim().is_empty() {
            proxy_string = "none".to_string();
        }
        let timeout = match b.get("timeout") {
            None | Some(Value::Null) => 10,
            Some(v) => v
                .as_i64()
                .or_else(|| v.as_u64().and_then(|n| i64::try_from(n).ok()))
                .ok_or_else(|| bad("设置格式错误：timeout 需要整数"))?
                .clamp(5, 60),
        } as u64;
        let api_base = s.0.cfg.endpoints.api.trim_end_matches('/').to_string();
        let nav_url = format!("{api_base}/x/web-interface/nav");
        let resolve_ip_info = api_base == "https://api.bilibili.com";
        let tester = ProxyTester::with_options(timeout, nav_url, resolve_ip_info);
        let results = tester.test_proxy_list(&proxy_string, 5);
        let output = ProxyTester::format_test_results(&results);
        Ok(Json(json!({
            "results": results,
            "output": output,
            "result": output,
            "text": output,
        })))
    })
    .await
}

async fn proxy_fetch(State(s): State<AppState>, body: axum::body::Bytes) -> ApiResult {
    let b = parse_optional_json_body(&body)?;
    blocking(move || {
        let api_url = b
            .get("api_url")
            .or_else(|| b.get("apiUrl"))
            .or_else(|| b.get("proxy_api_url"))
            .or_else(|| b.get("proxyApiUrl"))
            .or_else(|| b.get("url"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| misc_string(&s, "proxyApiUrl"));
        let api_url = api_url.trim().to_string();
        if api_url.is_empty() {
            return Err(bad("代理 API 地址不能为空"));
        }
        let protocol_choice = b
            .get("protocol")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| misc_string(&s, "proxyApiProtocol"));
        let protocol = normalize_protocol_choice(&protocol_choice);
        let mut count = b
            .get("count")
            .and_then(|v| v.as_i64())
            .unwrap_or(0);
        if count <= 0 {
            count = misc_i64(&s, "queueConcurrencyLimit");
        }
        if count <= 0 {
            let current = split_proxy_lines(&misc_string(&s, "https_proxy"));
            count = current.len().max(1) as i64;
        }
        s.0.settings
            .insert("proxyApiUrl", json!(api_url))
            .map_err(upstream)?;
        s.0.settings
            .insert("proxyApiProtocol", json!(protocol))
            .map_err(upstream)?;
        let result = fetch_proxy_api(&api_url, count, &protocol, None)
            .map_err(|e| upstream(e.0))?;
        if result.proxies.is_empty() {
            return Err(upstream("代理 API 返回成功，但没有解析到代理 IP 和端口"));
        }
        let proxy_string = result.proxies.join(",");
        let proxies_text = result.proxies.join("\n");
        let masked = mask_proxy_api_url(&api_url);
        s.0.settings
            .insert("https_proxy", json!(proxy_string))
            .map_err(upstream)?;
        let message = format!(
            "✅ 已获取 {} 个代理\nAPI: {}",
            result.proxies.len(),
            masked
        );
        Ok(Json(json!({
            "proxies": result.proxies,
            "count": result.proxies.len(),
            "proxy_string": proxy_string,
            "text": proxies_text,
            "masked_api_url": masked,
            "message": message,
            "result": message,
        })))
    })
    .await
}

async fn notify_test(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let c = notifier_config(&s);
        let m = NotifierManager::from_config(&c, s.0.cfg.notify_endpoints.clone());
        let (r, b) = c.retry_params();
        let res = m.send_all_sync("biliTickerBuy 测试推送", "这是一条测试消息", r, b);
        Ok(Json(json!(res
            .into_iter()
            .map(|(n, ok)| json!({"name": n, "ok": ok}))
            .collect::<Vec<_>>())))
    })
    .await
}

// ---------------- update tab ----------------
#[derive(Deserialize)]
struct UpdateQuery {
    #[serde(default)]
    channel: Option<String>,
}

async fn check_update(State(s): State<AppState>, Query(q): Query<UpdateQuery>) -> ApiResult {
    blocking(move || {
        let ch = if q.channel.as_deref() == Some("prerelease") {
            bili_update::Channel::Prerelease
        } else {
            bili_update::Channel::Stable
        };
        let r = bili_update::fetch_update(
            &BiliClient::new(s.0.cfg.endpoints.clone()),
            &s.0.cfg.releases_url,
            VERSION,
            ch,
        )
        .map_err(upstream)?;
        Ok(Json(
            json!({"current": VERSION, "update": r.map(|r| serde_json::to_value(r).unwrap())}),
        ))
    })
    .await
}

#[derive(Deserialize, Default)]
struct ApplyUpdateBody {
    #[serde(default)]
    channel: Option<String>,
}

/// Returns true when any saved task is running or queued.
fn has_active_tasks(s: &AppState) -> bool {
    let tasks = s.0.tasks.lock().unwrap();
    tasks.values().any(|t| {
        matches!(t.status.as_str(), "running" | "queued")
            || t.running
                .as_ref()
                .map(|flag| flag.load(Ordering::SeqCst))
                .unwrap_or(false)
    })
}

/// Resolves the installation layout targeted by the self-update endpoint.
fn resolve_update_layout(cfg: &ServerConfig) -> Result<bili_update::InstallLayout, String> {
    match &cfg.update_install_dir {
        Some(dir) => bili_update::detect_layout_in_dir(dir),
        None => {
            let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;
            bili_update::detect_layout_for_exe(&exe)
        }
    }
}

/// Converts a path to an absolute path without requiring it to exist.
fn absolute_path(path: &StdPath) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// Spawns the newly installed server binary with `--restart` and compatible env.
fn spawn_restart(
    layout: &bili_update::InstallLayout,
    cfg: &ServerConfig,
    listen_addr: &str,
) -> Result<u32, String> {
    let mut cmd = Command::new(&layout.exe_path);
    cmd.arg("--restart");
    cmd.stdin(Stdio::null());
    if let Ok(cwd) = std::env::current_dir() {
        cmd.current_dir(cwd);
    }
    cmd.env("BTB_BIND", listen_addr);
    cmd.env("BTB_DATA_DIR", absolute_path(&cfg.data_dir));
    if let Some(web) = &cfg.web_dist {
        cmd.env("BTB_WEB_DIST", absolute_path(web));
    }
    let mut pid_file: Option<PathBuf> = None;
    if layout.kind == bili_update::InstallKind::MacApp {
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            let log_dir = home.join("Library/Logs/biliTickerBuy");
            let _ = std::fs::create_dir_all(&log_dir);
            let log = log_dir.join("server.log");
            if let Ok(file) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&log)
            {
                if let Ok(stdout) = file.try_clone() {
                    cmd.stdout(Stdio::from(stdout));
                }
                if let Ok(stderr) = file.try_clone() {
                    cmd.stderr(Stdio::from(stderr));
                }
            }
            pid_file = Some(log_dir.join("server.pid"));
        }
    } else {
        cmd.stdout(Stdio::inherit());
        cmd.stderr(Stdio::inherit());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let child = cmd.spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    drop(child);
    if let Some(pid_file) = pid_file {
        let _ = std::fs::write(pid_file, format!("{pid}\n"));
    }
    Ok(pid)
}

/// Downloads and installs the selected release over the local installation, then restarts.
async fn apply_update(State(s): State<AppState>, Json(body): Json<ApplyUpdateBody>) -> ApiResult {
    let _apply_guard =
        s.0.apply_update
            .try_lock()
            .map_err(|_| ApiError(StatusCode::CONFLICT, "更新正在进行中，请稍候。".into()))?;
    s.0.update_in_progress.store(true, Ordering::SeqCst);
    let _flag_guard = UpdateFlagGuard { state: s.clone() };
    if has_active_tasks(&s) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "有任务正在运行，请先停止所有运行中的任务后再更新。".into(),
        ));
    }
    let channel = if body.channel.as_deref() == Some("prerelease") {
        bili_update::Channel::Prerelease
    } else {
        bili_update::Channel::Stable
    };
    let layout = resolve_update_layout(&s.0.cfg).map_err(bad)?;
    let platform = bili_update::Platform::current().map_err(bad)?;
    let releases_url = s.0.cfg.releases_url.clone();
    let endpoints = s.0.cfg.endpoints.clone();
    let current = VERSION;
    let user_agent = format!("biliTickerBuy/{current}");
    let layout_for_apply = layout.clone();
    let outcome = blocking(move || -> Result<bili_update::ApplyOutcome, ApiError> {
        let release =
            bili_update::fetch_update(&BiliClient::new(endpoints), &releases_url, current, channel)
                .map_err(upstream)?
                .ok_or_else(|| bad(format!("当前已是最新版本（{current}）。")))?;
        bili_update::apply_release(&layout_for_apply, &release, platform, &user_agent).map_err(bad)
    })
    .await?;
    let mut restarting = false;
    if s.0.cfg.update_restart {
        let listen_addr = s.0.listen_addr.lock().unwrap().clone().ok_or_else(|| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                "程序文件已更新，但无法确定当前监听地址，请手动重新启动 biliTickerBuy。".into(),
            )
        })?;
        spawn_restart(&layout, &s.0.cfg, &listen_addr).map_err(|e| {
            ApiError(
                StatusCode::INTERNAL_SERVER_ERROR,
                format!("程序文件已更新，但自动重启失败：{e}。请手动重新启动 biliTickerBuy。"),
            )
        })?;
        let state = s.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            state.request_shutdown();
            tokio::time::sleep(Duration::from_millis(450)).await;
            std::process::exit(0);
        });
        restarting = true;
    }
    let message = if restarting {
        format!("已更新到 {}，服务正在重启…", outcome.tag_name)
    } else {
        format!("已更新到 {}", outcome.tag_name)
    };
    Ok(Json(json!({
        "ok": true,
        "current": VERSION,
        "version": outcome.version,
        "tag_name": outcome.tag_name,
        "replaced": outcome.replaced,
        "restarting": restarting,
        "message": message,
    })))
}

// ---------------- time ----------------
async fn time_state(State(s): State<AppState>) -> ApiResult {
    let t = s.0.time.lock().unwrap();
    Ok(Json(
        json!({"timeoffset": t.timeoffset, "source": t.countdown_time_source(), "ntp_servers": t.ntp_servers}),
    ))
}

async fn time_sync(State(s): State<AppState>) -> ApiResult {
    blocking(move || {
        let mut t = s.0.time.lock().unwrap().clone();
        if !t.ntp_servers.is_empty() {
            t.sync_time(None);
        }
        let out = json!({"timeoffset": t.timeoffset, "source": t.countdown_time_source()});
        *s.0.time.lock().unwrap() = t;
        Ok(Json(out))
    })
    .await
}

#[cfg(test)]
mod clash_selection_tests {
    use super::*;

    /// Builds a minimal persisted task used to exercise Clash node allocation.
    fn clash_task_full(
        id: u64,
        account_uid: &str,
        status: &str,
        use_clash_proxy: bool,
        url: Option<&str>,
    ) -> TaskEntry {
        TaskEntry {
            id,
            name: format!("task-{id}"),
            account_uid: account_uid.to_string(),
            account_name: account_uid.to_string(),
            project_input: String::new(),
            date: None,
            project_id: 0,
            project_url: String::new(),
            project_name: String::new(),
            ticket_display: String::new(),
            sale_start: String::new(),
            ticket_index: 0,
            buyer_indices: Vec::new(),
            address_index: 0,
            buyer: String::new(),
            tel: String::new(),
            time_start: String::new(),
            interval_ms: 0,
            retry_limit: 0,
            max_rounds: None,
            notify: false,
            prearm: false,
            use_clash_proxy,
            clash_proxy_url: url.map(str::to_string),
            created_at: 0,
            updated_at: 0,
            status: status.into(),
            result: None,
            running: None,
        }
    }

    /// Builds an idle/empty-account Clash task fixture.
    fn clash_task(id: u64, use_clash_proxy: bool, url: Option<&str>) -> TaskEntry {
        clash_task_full(id, "", "idle", use_clash_proxy, url)
    }

    /// Returns a three-listener test pool ordered deterministically.
    fn three_port_pool() -> Vec<String> {
        vec![
            "http://127.0.0.1:1001".to_string(),
            "http://127.0.0.1:1002".to_string(),
            "http://127.0.0.1:1003".to_string(),
        ]
    }

    /// Verifies new tasks pick the least-used healthy Clash listener URL.
    #[test]
    fn select_clash_proxy_prefers_least_used_node() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        tasks.insert(2, clash_task(2, false, Some("http://127.0.0.1:1002")));
        tasks.insert(3, clash_task(3, true, None));
        let (url, proxies) = select_clash_proxy(&pool, &tasks, 3, "", None, None).unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
        assert_eq!(proxies, vec!["http://127.0.0.1:1002"]);
    }

    /// Verifies restarting a task keeps its own healthy node when still free.
    #[test]
    fn select_clash_proxy_keeps_existing_unused_url() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        let (url, _) = select_clash_proxy(
            &pool,
            &tasks,
            3,
            "",
            Some(1),
            Some("http://127.0.0.1:1001"),
        )
        .unwrap();
        assert_eq!(url, "http://127.0.0.1:1001");
    }

    /// Verifies a stored URL conflicting with another task or missing from the
    /// healthy pool falls back to the least-used healthy node.
    #[test]
    fn select_clash_proxy_replaces_conflicting_or_stale_url() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        tasks.insert(2, clash_task(2, true, Some("http://127.0.0.1:1001")));
        let (url, _) = select_clash_proxy(
            &pool,
            &tasks,
            3,
            "",
            Some(1),
            Some("http://127.0.0.1:1001"),
        )
        .unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
        let (stale, _) = select_clash_proxy(
            &pool,
            &tasks,
            3,
            "",
            Some(1),
            Some("http://127.0.0.1:9"),
        )
        .unwrap();
        assert_eq!(stale, "http://127.0.0.1:1002");
    }

    /// Verifies distinct accounts receive distinct listeners in deterministic order.
    #[test]
    fn select_clash_proxy_assigns_distinct_ports_to_accounts() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        let (b, _) = select_clash_proxy(&pool, &tasks, 3, "B", None, None).unwrap();
        assert_eq!(b, "http://127.0.0.1:1002");
        tasks.insert(
            2,
            clash_task_full(2, "B", "idle", true, Some("http://127.0.0.1:1002")),
        );
        let (c, _) = select_clash_proxy(&pool, &tasks, 3, "C", None, None).unwrap();
        assert_eq!(c, "http://127.0.0.1:1003");
    }

    /// Verifies every task of one account sticks to the same listener port.
    #[test]
    fn select_clash_proxy_sticks_same_account_to_same_port() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1002")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "B", "running", true, Some("http://127.0.0.1:1001")),
        );
        let (url, _) = select_clash_proxy(&pool, &tasks, 3, "A", None, None).unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
    }

    /// Verifies the port cap is enforced and overflow reuses ports least-used
    /// while preferring listeners without active tasks.
    #[test]
    fn select_clash_proxy_enforces_cap_and_reuses_least_used_port() {
        let pool = vec![
            "http://127.0.0.1:1001".to_string(),
            "http://127.0.0.1:1002".to_string(),
            "http://127.0.0.1:1003".to_string(),
            "http://127.0.0.1:1004".to_string(),
        ];
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "B", "idle", true, Some("http://127.0.0.1:1002")),
        );
        let (c, _) = select_clash_proxy(&pool, &tasks, 2, "C", None, None).unwrap();
        assert_eq!(c, "http://127.0.0.1:1002");
        // Existing URLs beyond the cap are never retained.
        let (outside, _) = select_clash_proxy(&pool, &tasks, 2, "A", None, Some("http://127.0.0.1:1004"))
            .unwrap();
        assert_eq!(outside, "http://127.0.0.1:1001");
        // With all ports active, tie-break by pool order is deterministic.
        let mut active = BTreeMap::new();
        active.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        active.insert(
            2,
            clash_task_full(2, "B", "running", true, Some("http://127.0.0.1:1002")),
        );
        let (overflow, _) = select_clash_proxy(&pool, &active, 2, "C", None, None).unwrap();
        assert_eq!(overflow, "http://127.0.0.1:1001");
    }

    /// Verifies saved tasks are normalized into the capped pool and keep one
    /// listener per account while active tasks retain their in-cap port.
    #[test]
    fn normalize_saved_clash_assignments_respects_cap_and_account_mapping() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:9999")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "A", "idle", true, Some("http://127.0.0.1:1002")),
        );
        tasks.insert(
            3,
            clash_task_full(3, "B", "idle", true, Some("http://127.0.0.1:1003")),
        );
        tasks.insert(
            4,
            clash_task_full(4, "C", "running", true, Some("http://127.0.0.1:1004")),
        );
        normalize_saved_clash_assignments(&mut tasks, &pool, 2, None);
        let a1 = tasks[&1].clash_proxy_url.as_deref().unwrap();
        let a2 = tasks[&2].clash_proxy_url.as_deref().unwrap();
        let c = tasks[&4].clash_proxy_url.as_deref().unwrap();
        assert_eq!(a1, a2);
        assert!(a1 == "http://127.0.0.1:1001" || a1 == "http://127.0.0.1:1002");
        assert!(c == "http://127.0.0.1:1001" || c == "http://127.0.0.1:1002");
        let b = tasks[&3].clash_proxy_url.as_deref().unwrap();
        assert!(b == "http://127.0.0.1:1001" || b == "http://127.0.0.1:1002");
    }

    /// Verifies an empty healthy pool reports a user-facing allocation error.
    #[test]
    fn select_clash_proxy_rejects_empty_pool() {
        let tasks = BTreeMap::new();
        let error = select_clash_proxy(&[], &tasks, 3, "", None, None).unwrap_err();
        assert!(error.contains("Clash 节点均不可用"), "{error}");
    }
}
