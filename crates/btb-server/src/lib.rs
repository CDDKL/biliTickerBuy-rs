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
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::broadcast;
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
    /// Empty = skip NTP (offline tests).
    pub ntp_servers: Vec<String>,
}

impl ServerConfig {
    pub fn offline(base: &str, data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            web_dist: None,
            endpoints: Endpoints::all(base),
            notify_endpoints: NotifyEndpoints::all(base),
            releases_url: format!("{}/repos/releases", base.trim_end_matches('/')),
            ntp_servers: vec![],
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
        }
    }
}

struct Task {
    id: u64,
    name: String,
    status: String,
    running: Arc<AtomicBool>,
    result: Option<Value>,
}

pub struct Inner {
    cfg: ServerConfig,
    cookies: CookieManager,
    settings: KvStore,
    tasks: Mutex<BTreeMap<u64, Task>>,
    log: Mutex<VecDeque<Value>>,
    tx: broadcast::Sender<Value>,
    seq: AtomicU64,
    task_seq: AtomicU64,
    contexts: Mutex<BTreeMap<i64, PurchaseContext>>,
    time: Mutex<bili_time::TimeUtil>,
}

#[derive(Clone)]
pub struct AppState(pub Arc<Inner>);

impl AppState {
    pub fn new(cfg: ServerConfig) -> std::io::Result<Self> {
        std::fs::create_dir_all(cfg.data_dir.join("configs"))?;
        let cookies = CookieManager::new(KvStore::open(cfg.data_dir.join("cookies.json"))?);
        let settings = KvStore::open(cfg.data_dir.join("config.json"))?;
        let mut time = bili_time::TimeUtil::new(&cfg.endpoints.show);
        time.ntp_servers = cfg.ntp_servers.clone();
        Ok(Self(Arc::new(Inner {
            cookies,
            settings,
            tasks: Default::default(),
            log: Default::default(),
            tx: broadcast::channel(1024).0,
            seq: AtomicU64::new(0),
            task_seq: AtomicU64::new(0),
            contexts: Default::default(),
            time: Mutex::new(time),
            cfg,
        })))
    }
    fn client(&self) -> BiliClient {
        let c = BiliClient::new(self.0.cfg.endpoints.clone());
        if let Ok(ck) = self.0.cookies.get_cookies(false) {
            c.set_cookie_header(bili_auth::cookies_header(&ck));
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
            get(|| async { Json(json!({"ok": true, "version": VERSION})) }),
        )
        .route("/auth/state", get(auth_state))
        .route("/auth/qr", post(qr_start))
        .route("/auth/qr/poll", post(qr_poll))
        .route("/auth/cookies", post(import_cookies))
        .route("/auth/phone", put(set_phone))
        .route("/accounts/{uid}/switch", post(switch_account))
        .route("/accounts/{uid}", delete(remove_account))
        .route("/project", get(project_context))
        .route("/configs", get(list_configs).post(generate_config))
        .route("/configs/{name}", get(read_config).delete(delete_config))
        .route("/tasks", get(list_tasks).post(start_tasks))
        .route("/tasks/{id}/stop", post(stop_task))
        .route("/logs", get(log_snapshot))
        .route("/logs/stream", get(log_stream))
        .route("/settings", get(get_settings).put(put_settings))
        .route("/notify/test", post(notify_test))
        .route("/update", get(check_update))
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

async fn switch_account(State(s): State<AppState>, Path(uid): Path<String>) -> ApiResult {
    let a = s.0.cookies.switch_account(&uid).map_err(bad)?;
    Ok(Json(json!({"uid": a.uid, "name": a.name})))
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
}

async fn project_context(State(s): State<AppState>, Query(q): Query<ProjectQuery>) -> ApiResult {
    blocking(move || {
        let c = s.client();
        let me =
            s.0.cookies
                .get_cookies(false)
                .ok()
                .map(|ck| bili_auth::fetch_username(&c, &ck))
                .unwrap_or_else(|| "Not login".into());
        let phone = s.0.cookies.phone().unwrap_or_default();
        let ctx =
            bili_project::fetch_purchase_context(&c, &q.input, q.date.as_deref(), &me, &phone)
                .map_err(upstream)?;
        s.0.contexts
            .lock()
            .unwrap()
            .insert(ctx.project_id, ctx.clone());
        Ok(Json(serde_json::to_value(ctx).unwrap()))
    })
    .await
}

#[derive(Deserialize)]
struct GenerateBody {
    project_id: i64,
    #[serde(flatten)]
    selection: Selection,
}

async fn generate_config(State(s): State<AppState>, Json(b): Json<GenerateBody>) -> ApiResult {
    let ctx =
        s.0.contexts
            .lock()
            .unwrap()
            .get(&b.project_id)
            .cloned()
            .ok_or_else(|| bad("请先查询活动"))?;
    let cookies = s.0.cookies.get_cookies(false).unwrap_or_default();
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

// ---------------- go tab (tab/go.py) ----------------
#[derive(Deserialize)]
struct StartBody {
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
}
fn yes() -> bool {
    true
}

async fn start_tasks(State(s): State<AppState>, Json(b): Json<StartBody>) -> ApiResult {
    if b.configs.is_empty() {
        return Err(bad("请至少选择一个配置"));
    }
    let configs: Vec<(String, Value)> = b
        .configs
        .iter()
        .map(|n| load_config(&s, n).map(|c| (n.clone(), c)))
        .collect::<Result<_, _>>()?;
    if !b.time_start.is_empty()
        && bili_purchase::helpers::parse_beijing_time(&b.time_start).is_none()
    {
        return Err(bad("时间格式错误，应为 YYYY-MM-DD HH:MM:SS"));
    }
    let gap = Duration::from_millis(b.interval_ms.unwrap_or(300).max(1));
    let limiter = SharedLimiter::every(gap); // one bucket across accounts started together
    let mut ids = vec![];
    for (name, cfg) in configs {
        let id = s.0.task_seq.fetch_add(1, Ordering::SeqCst) + 1;
        let running = Arc::new(AtomicBool::new(true));
        s.0.tasks.lock().unwrap().insert(
            id,
            Task {
                id,
                name: name.clone(),
                status: "running".into(),
                running: running.clone(),
                result: None,
            },
        );
        let opts = BuyOptions {
            time_start: b.time_start.clone(),
            retry_limit: b
                .retry_limit
                .unwrap_or(bili_purchase::flow::DEFAULT_CREATE_RETRY_LIMIT),
            request_interval: gap,
            min_request_gap: gap,
            limiter: Some(limiter.clone()),
            max_rounds: b.max_rounds,
            prearm: b.prearm,
            ..Default::default()
        };
        let st = s.clone();
        let notify = b.notify;
        std::thread::spawn(move || run_task(st, id, name, cfg, opts, running, notify));
        ids.push(id);
    }
    Ok(Json(json!({"task_ids": ids})))
}

fn run_task(
    s: AppState,
    id: u64,
    name: String,
    cfg: Value,
    opts: BuyOptions,
    running: Arc<AtomicBool>,
    notify: bool,
) {
    s.emit(
        Some(id),
        json!({"kind": "log", "message": format!("开始任务：{name}")}),
    );
    let client = BiliClient::new(s.0.cfg.endpoints.clone());
    let mut time = s.0.time.lock().unwrap().clone();
    if !time.ntp_servers.is_empty() {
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
    if let Some(t) = s.0.tasks.lock().unwrap().get_mut(&id) {
        t.status = status.into();
        t.result = Some(summary.clone());
    }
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
    Ok(Json(json!(t
        .values()
        .map(|t| json!({"id": t.id, "name": t.name, "status": t.status, "result": t.result}))
        .collect::<Vec<_>>())))
}

async fn stop_task(State(s): State<AppState>, Path(id): Path<u64>) -> ApiResult {
    let t = s.0.tasks.lock().unwrap();
    let t = t
        .get(&id)
        .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    t.running.store(false, Ordering::SeqCst);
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

// ---------------- settings tab (notify + misc) ----------------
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
    Ok(Json(serde_json::to_value(notifier_config(&s)).unwrap()))
}

async fn put_settings(State(s): State<AppState>, Json(b): Json<Value>) -> ApiResult {
    let mut merged = serde_json::to_value(notifier_config(&s)).unwrap();
    for (k, v) in b.as_object().ok_or_else(|| bad("需要 JSON 对象"))? {
        if !setting_keys().contains(k) {
            return Err(bad(format!("未知设置项：{k}")));
        }
        merged[k] = v.clone();
    }
    let parsed: NotifierConfig =
        serde_json::from_value(merged).map_err(|e| bad(format!("设置格式错误：{e}")))?;
    let v = serde_json::to_value(&parsed).unwrap();
    for k in setting_keys() {
        s.0.settings.insert(&k, v[&k].clone()).map_err(upstream)?;
    }
    Ok(Json(v))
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
