//! Project lookup and ticket-config file routes.
use crate::error::{bad, blocking, upstream, ApiError, ApiResult};
use crate::services::config_files::{load_config, safe_name};
use crate::state::AppState;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use bili_core::auth::Cookie;
use bili_core::ticket::Selection;
use serde::Deserialize;
use serde_json::{json, Value};

/// Registers the project and config-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/project", get(project_context))
        .route("/configs", get(list_configs).post(generate_config))
        .route("/configs/{name}", get(read_config).delete(delete_config))
}

/// Query parameters for resolving a project context.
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
            let account =
                s.0.cookies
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

/// Looks up project/ticket/buyer/address data using the requested account and caches the context.
async fn project_context(State(s): State<AppState>, Query(q): Query<ProjectQuery>) -> ApiResult {
    blocking(move || {
        let (account_name, cookies) = resolve_account_cookies(&s, q.uid.as_deref())?;
        let c = s.client_with_cookies(&cookies);
        let me = if q.uid.is_some() {
            account_name
        } else if cookies.is_empty() {
            "Not login".into()
        } else {
            bili_core::auth::fetch_username(&c, &cookies)
        };
        let phone = s.0.cookies.phone().unwrap_or_default();
        let ctx =
            bili_core::ticket::fetch_purchase_context(&c, &q.input, q.date.as_deref(), &me, &phone)
                .map_err(upstream)?;
        s.0.contexts
            .lock()
            .unwrap()
            .insert((q.uid.unwrap_or_default(), ctx.project_id), ctx.clone());
        Ok(Json(serde_json::to_value(ctx).unwrap()))
    })
    .await
}

/// Request body for generating a config from a cached project context.
#[derive(Deserialize)]
struct GenerateBody {
    project_id: i64,
    #[serde(default)]
    uid: Option<String>,
    #[serde(flatten)]
    selection: Selection,
}

/// Builds and persists a ticket config from a previously looked-up project context.
async fn generate_config(State(s): State<AppState>, Json(b): Json<GenerateBody>) -> ApiResult {
    let ctx =
        s.0.contexts
            .lock()
            .unwrap()
            .get(&(b.uid.clone().unwrap_or_default(), b.project_id))
            .cloned()
            .ok_or_else(|| bad("请先查询活动"))?;
    let (_, cookies) = resolve_account_cookies(&s, b.uid.as_deref())?;
    let cfg = bili_core::ticket::build_ticket_config(&ctx, &b.selection, &cookies).map_err(bad)?;
    let name = bili_core::ticket::config_file_name(&cfg);
    std::fs::write(
        s.0.cfg.data_dir.join("configs").join(&name),
        serde_json::to_string_pretty(&cfg).unwrap(),
    )
    .map_err(upstream)?;
    Ok(Json(json!({
        "name": name,
        "config": redact(&cfg),
        "identity": bili_core::ticket::buyer_identity_line(&cfg)
    })))
}

/// Never send cookies back to the browser.
fn redact(cfg: &Value) -> Value {
    let mut c = cfg.clone();
    if let Some(o) = c.as_object_mut() {
        o.remove("cookies");
    }
    c
}

/// Lists saved ticket configs with summary fields and buyer identity previews.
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
        out.push(json!({
            "name": name,
            "detail": v["detail"],
            "sale_start": v["sale_start"],
            "username": v["username"],
            "identity": bili_core::ticket::buyer_identity_line(&v)
        }));
    }
    out.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(Json(json!(out)))
}

/// Reads one saved config and returns it with cookies removed.
async fn read_config(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    Ok(Json(redact(&load_config(&s, &name)?)))
}

/// Deletes one saved config by filename.
async fn delete_config(State(s): State<AppState>, Path(name): Path<String>) -> ApiResult {
    std::fs::remove_file(s.0.cfg.data_dir.join("configs").join(safe_name(&name)?))
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, "配置不存在".into()))?;
    Ok(Json(json!({"removed": name})))
}
