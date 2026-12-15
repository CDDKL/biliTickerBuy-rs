//! Update-check and local self-update routes.
use crate::config::ServerConfig;
use crate::error::{bad, blocking, upstream, ApiError, ApiResult};
use crate::services::tasks::has_active_tasks;
use crate::state::{AppState, UpdateFlagGuard};
use crate::VERSION;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use bili_core::net::BiliClient;
use serde::Deserialize;
use serde_json::json;
use std::path::{Path as StdPath, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::Duration;

/// Registers the update-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/update", get(check_update))
        .route("/update/apply", post(apply_update))
}

/// Query parameters for checking releases.
#[derive(Deserialize)]
struct UpdateQuery {
    #[serde(default)]
    channel: Option<String>,
}

/// Checks GitHub releases for a newer version on the requested channel.
async fn check_update(State(s): State<AppState>, Query(q): Query<UpdateQuery>) -> ApiResult {
    blocking(move || {
        let ch = if q.channel.as_deref() == Some("prerelease") {
            bili_core::update::Channel::Prerelease
        } else {
            bili_core::update::Channel::Stable
        };
        let r = bili_core::update::fetch_update(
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

/// Request body for applying a self-update.
#[derive(Deserialize, Default)]
struct ApplyUpdateBody {
    #[serde(default)]
    channel: Option<String>,
}

/// Resolves the installation layout targeted by the self-update endpoint.
fn resolve_update_layout(cfg: &ServerConfig) -> Result<bili_core::update::InstallLayout, String> {
    match &cfg.update_install_dir {
        Some(dir) => bili_core::update::detect_layout_in_dir(dir),
        None => {
            let exe = std::env::current_exe().map_err(|e| format!("无法定位当前程序路径：{e}"))?;
            bili_core::update::detect_layout_for_exe(&exe)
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
    layout: &bili_core::update::InstallLayout,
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
    if layout.kind == bili_core::update::InstallKind::MacApp {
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
        bili_core::update::Channel::Prerelease
    } else {
        bili_core::update::Channel::Stable
    };
    let layout = resolve_update_layout(&s.0.cfg).map_err(bad)?;
    let platform = bili_core::update::Platform::current().map_err(bad)?;
    let releases_url = s.0.cfg.releases_url.clone();
    let endpoints = s.0.cfg.endpoints.clone();
    let current = VERSION;
    let user_agent = format!("biliTickerBuy/{current}");
    let layout_for_apply = layout.clone();
    let outcome = blocking(
        move || -> Result<bili_core::update::ApplyOutcome, ApiError> {
            let release = bili_core::update::fetch_update(
                &BiliClient::new(endpoints),
                &releases_url,
                current,
                channel,
            )
            .map_err(upstream)?
            .ok_or_else(|| bad(format!("当前已是最新版本（{current}）。")))?;
            bili_core::update::apply_release(&layout_for_apply, &release, platform, &user_agent)
                .map_err(bad)
        },
    )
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
