//! Task persistence, scheduling, execution, and run-parameter resolution.
use crate::error::{bad, ApiError};
use crate::models::{RunParams, StartBody, TaskEntry};
use crate::services::settings::{load_runtime_settings, misc_string};
use crate::state::AppState;
use crate::util::now_ms;
use axum::http::StatusCode;
use bili_core::engine::flow::{BuyOptions, BuyOutcome};
use bili_core::engine::throttle::SharedLimiter;
use bili_core::engine::{RunOverrides, RuntimeSettings};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::path::Path as StdPath;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Loads saved tasks from `<data_dir>/tasks.json`; interrupted runs become stopped.
pub fn load_tasks_file(dir: &StdPath) -> std::io::Result<BTreeMap<u64, TaskEntry>> {
    let path = dir.join("tasks.json");
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let raw = std::fs::read_to_string(&path)?;
    let mut list: Vec<TaskEntry> = serde_json::from_str(&raw)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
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
pub fn persist_tasks(s: &AppState) -> std::io::Result<()> {
    let tasks = s.0.tasks.lock().unwrap();
    let list: Vec<&TaskEntry> = tasks.values().collect();
    let path = s.0.cfg.data_dir.join("tasks.json");
    std::fs::write(path, serde_json::to_string_pretty(&list).unwrap())
}

/// Validates the optional Beijing start time (`YYYY-MM-DD HH:MM:SS`).
pub fn validate_start_time(time_start: &str) -> Result<(), ApiError> {
    if !time_start.is_empty()
        && bili_core::engine::helpers::parse_beijing_time(time_start).is_none()
    {
        return Err(bad("时间格式错误，应为 YYYY-MM-DD HH:MM:SS"));
    }
    Ok(())
}

/// Builds the effective per-task proxy list, rejecting an empty pool.
pub fn effective_task_proxies(s: &AppState) -> Result<Vec<String>, ApiError> {
    let settings = load_runtime_settings(s);
    bili_core::engine::effective_proxies(&settings).map_err(bad)
}

/// Resolves request interval/retry overrides against saved settings defaults.
pub fn resolve_run_params(s: &AppState, b: &StartBody, use_clash_proxy: bool) -> RunParams {
    let settings = load_runtime_settings(s);
    let base = RunOverrides {
        time_start: Some(b.time_start.clone()),
        interval_ms: b.interval_ms,
        retry_limit: b.retry_limit,
        max_rounds: b.max_rounds,
        notify: Some(b.notify),
        prearm: Some(b.prearm),
    }
    .resolve(&settings);
    RunParams::new(base, use_clash_proxy)
}

/// Returns the initial task status for the configured proxy strategy.
pub fn initial_task_status(s: &AppState) -> &'static str {
    if misc_string(s, "proxyAssignmentStrategy") == "queue" {
        "queued"
    } else {
        "running"
    }
}

/// Builds per-task buy options from resolved run parameters and settings.
pub fn build_task_buy_options(
    settings: &RuntimeSettings,
    params: &RunParams,
    limiter: Arc<SharedLimiter>,
    gap: Duration,
) -> BuyOptions {
    bili_core::engine::build_buy_options(settings, params, limiter, gap)
}

/// Splits the effective proxy pool across tasks round-robin (balanced mode).
pub fn split_task_proxies(proxies: &[String], task_num: usize) -> Vec<Vec<String>> {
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
pub fn task_card(t: &TaskEntry) -> Value {
    serde_json::to_value(t).unwrap()
}

/// Returns whether `flag` is still the active run flag stored for `t`.
pub fn is_active_run(t: &TaskEntry, flag: &Arc<AtomicBool>) -> bool {
    t.running
        .as_ref()
        .is_some_and(|stored| Arc::ptr_eq(stored, flag))
}

/// Inserts a new task entry into the task map and returns it with its stop flag.
pub fn register_task_entry(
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

/// Builds a persisted task record from a legacy uploaded/generated config.
pub fn legacy_task_record(name: &str, cfg: &Value, params: &RunParams) -> TaskEntry {
    // Reads a string field from a config object, defaulting to empty.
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
pub fn spawn_task_runs(
    s: &AppState,
    items: Vec<(u64, String, Value, Arc<AtomicBool>)>,
    params: &RunParams,
    settings: &RuntimeSettings,
    task_proxies: &[String],
) {
    let strategy = settings.proxy_assignment_strategy.as_str();
    let gap = Duration::from_millis(params.interval_ms.max(1));
    let limiter = SharedLimiter::every(gap); // one bucket across accounts started together

    if strategy == "queue" {
        let queue_limit = settings.queue_concurrency_limit;
        let mut worker_count = task_proxies.len();
        if queue_limit > 0 {
            worker_count = worker_count.min(queue_limit as usize);
        }
        worker_count = worker_count.min(items.len()).max(1);
        let pending: VecDeque<(u64, String, Value, Arc<AtomicBool>)> = items.into_iter().collect();
        let pending = std::sync::Arc::new(Mutex::new(pending));
        let opts_base = build_task_buy_options(settings, params, limiter.clone(), gap);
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
            let opts = build_task_buy_options(settings, params, limiter.clone(), gap);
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
        let opts = build_task_buy_options(settings, params, limiter.clone(), gap);
        let st = s.clone();
        let notify = params.notify;
        let settings = settings.clone();
        std::thread::spawn(move || {
            run_task(st, id, name, cfg, opts, running, notify, settings, proxies)
        });
    }
}

/// Returns an error when a self-update is in progress and tasks cannot be started.
pub fn ensure_not_updating(s: &AppState) -> Result<(), ApiError> {
    if s.0.update_in_progress.load(Ordering::SeqCst) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            "正在进行本地更新，请等待更新完成后再启动任务。".into(),
        ));
    }
    Ok(())
}

/// Runs one buy task on the current thread, updating task state and emitting events.
#[allow(clippy::too_many_arguments)]
pub fn run_task(
    s: AppState,
    id: u64,
    name: String,
    cfg: Value,
    opts: BuyOptions,
    running: Arc<AtomicBool>,
    notify: bool,
    settings: RuntimeSettings,
    proxies: Vec<String>,
) {
    s.emit(
        Some(id),
        json!({"kind": "log", "message": format!("开始任务：{name}")}),
    );
    let run_flag = running.clone();
    let client = match bili_core::engine::build_client(&s.0.cfg.endpoints, &settings, &proxies) {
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
                json!({"kind": "task_end", "status": "failed", "message": "任务结束：failed"}),
            );
            return;
        }
    };
    let mut time = s.0.time.lock().unwrap().clone();
    if let Some(line) = bili_core::engine::sync_time(&mut time, &client, settings.use_local_time) {
        s.emit(Some(id), json!({"kind": "log", "message": line}));
    }
    let result =
        bili_core::engine::run_buy_with_time(&client, cfg, opts, &time, running, &mut |e| {
            s.emit(Some(id), serde_json::to_value(&e).unwrap())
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
            if bili_core::engine::helpers::create_order_terminal_rule(*err).map(|r| r.status)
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
    s.emit(
        Some(id),
        json!({"kind": "task_end", "status": status, "result": summary, "message": format!("任务结束：{status}")}),
    );
    if notify && status == "success" {
        let notify_settings = load_runtime_settings(&s);
        let res = bili_core::engine::send_success_notifications(
            &notify_settings,
            &s.0.cfg.notify_endpoints,
            "抢票成功",
            &format!("{name} 抢票成功，请尽快支付"),
        );
        if !res.is_empty() {
            s.emit(
                Some(id),
                json!({"kind": "log", "message": format!("推送结果：{res:?}")}),
            );
        }
    }
}

/// Returns true when any saved task is running or queued.
pub fn has_active_tasks(s: &AppState) -> bool {
    let tasks = s.0.tasks.lock().unwrap();
    tasks.values().any(|t| {
        matches!(t.status.as_str(), "running" | "queued")
            || t.running
                .as_ref()
                .map(|flag| flag.load(Ordering::SeqCst))
                .unwrap_or(false)
    })
}
