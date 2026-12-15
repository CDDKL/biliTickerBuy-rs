//! Task CRUD and lifecycle routes (list, create, edit, start, stop, delete, export).
use crate::error::{bad, blocking, upstream, ApiError, ApiResult};
use crate::models::{RunParams, StartBody, TaskEntry};
use crate::services::clash::pick_clash_proxy;
use crate::services::config_files::{
    load_config, safe_name, unique_config_file_name, write_new_config,
};
use crate::services::settings::load_runtime_settings;
use crate::services::tasks::{
    effective_task_proxies, ensure_not_updating, initial_task_status, legacy_task_record,
    persist_tasks, register_task_entry, resolve_run_params, spawn_task_runs, task_card,
    validate_start_time,
};
use crate::state::AppState;
use crate::util::now_ms;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bili_core::engine::RunParams as RuntimeRunParams;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Registers the task-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/tasks", get(list_tasks).post(start_tasks))
        .route("/tasks/{id}", put(update_task).delete(delete_task))
        .route("/tasks/{id}/start", post(start_task))
        .route("/tasks/{id}/config", get(task_config))
        .route("/tasks/{id}/stop", post(stop_task))
}

/// Lists all persisted task cards.
async fn list_tasks(State(s): State<AppState>) -> ApiResult {
    let t = s.0.tasks.lock().unwrap();
    Ok(Json(Value::Array(t.values().map(task_card).collect())))
}

/// Creates a persisted task from a draft or starts legacy saved configs in a batch.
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
    let settings = load_runtime_settings(&s);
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

/// Creates a persisted task from the add/edit modal draft, writes its config, and starts it.
async fn create_draft_task(s: AppState, b: StartBody) -> ApiResult {
    validate_start_time(&b.time_start)?;
    let selection = b
        .selection()
        .ok_or_else(|| bad("请先查询活动并选择票档、购票人和收货地址"))?;
    let uid = b.account_uid.clone().ok_or_else(|| bad("请选择抢票账号"))?;
    let account =
        s.0.cookies
            .find_by_uid(&uid)
            .ok_or_else(|| bad(format!("账号不存在：{uid}")))?;
    let project_id = b.project_id.ok_or_else(|| bad("请先查询活动"))?;
    let ctx =
        s.0.contexts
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
    let cfg =
        bili_core::ticket::build_ticket_config(&ctx, &selection, &account.cookies).map_err(bad)?;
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
    let settings = load_runtime_settings(&s);
    spawn_task_runs(
        &s,
        vec![(entry.id, entry.name.clone(), cfg, running)],
        &params,
        &settings,
        &task_proxies,
    );
    Ok(Json(
        json!({"task_ids": [entry.id], "task": task_card(&entry)}),
    ))
}

/// Updates a saved task: stops any active run, regenerates its config and resets it to idle.
async fn update_task(
    State(s): State<AppState>,
    Path(id): Path<u64>,
    Json(b): Json<StartBody>,
) -> ApiResult {
    let existing =
        s.0.tasks
            .lock()
            .unwrap()
            .get(&id)
            .cloned()
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    validate_start_time(&b.time_start)?;
    let selection = b
        .selection()
        .ok_or_else(|| bad("请先查询活动并选择票档、购票人和收货地址"))?;
    let uid = b.account_uid.clone().ok_or_else(|| bad("请选择抢票账号"))?;
    let account =
        s.0.cookies
            .find_by_uid(&uid)
            .ok_or_else(|| bad(format!("账号不存在：{uid}")))?;
    let project_id = b.project_id.ok_or_else(|| bad("请先查询活动"))?;
    let ctx =
        s.0.contexts
            .lock()
            .unwrap()
            .get(&(uid.clone(), project_id))
            .cloned()
            .ok_or_else(|| bad("请先查询活动"))?;
    let cfg =
        bili_core::ticket::build_ticket_config(&ctx, &selection, &account.cookies).map_err(bad)?;
    let ticket = ctx
        .ticket_options
        .get(selection.ticket_index)
        .cloned()
        .unwrap_or(Value::Null);
    let params = resolve_run_params(
        &s,
        &b,
        b.use_clash_proxy.unwrap_or(existing.use_clash_proxy),
    );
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
    let base = bili_core::ticket::config_file_name(&cfg);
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
        let old_shared =
            s.0.tasks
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
    let existing =
        s.0.tasks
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
    let params = RunParams::new(
        RuntimeRunParams {
            time_start: existing.time_start.clone(),
            interval_ms: existing.interval_ms.max(1),
            retry_limit: existing.retry_limit.max(1),
            max_rounds: existing.max_rounds,
            notify: existing.notify,
            prearm: existing.prearm,
        },
        existing.use_clash_proxy,
    );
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
    let settings = load_runtime_settings(&s);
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
    let removed =
        s.0.tasks
            .lock()
            .unwrap()
            .remove(&id)
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    if let Some(running) = &removed.running {
        running.store(false, Ordering::SeqCst);
    }
    let still_used =
        s.0.tasks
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
    let name =
        s.0.tasks
            .lock()
            .unwrap()
            .get(&id)
            .map(|t| t.name.clone())
            .ok_or_else(|| ApiError(StatusCode::NOT_FOUND, "任务不存在".into()))?;
    Ok(Json(load_config(&s, &name)?))
}

/// Requests the running task to stop.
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
