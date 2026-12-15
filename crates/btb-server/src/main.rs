//! `btb-server`: serve the Web UI + local API. Binds 127.0.0.1 unless `BTB_BIND` says otherwise.
use std::path::PathBuf;

/// Locates the bundled Web UI directory when `BTB_WEB_DIST` was not set.
/// Returns the first candidate containing `index.html`, checking `./web` next to
/// the executable and `./apps/webui/dist` under the current working directory.
fn bundled_web_dist() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("web"));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("apps/webui/dist"));
    }
    candidates.into_iter().find(|p| p.join("index.html").is_file())
}

/// Starts the local axum server with graceful Ctrl-C shutdown.
#[tokio::main]
async fn main() {
    let mut cfg = btb_server::ServerConfig::from_env();
    if cfg.web_dist.is_none() {
        cfg.web_dist = bundled_web_dist();
    }
    let bind = std::env::var("BTB_BIND").unwrap_or_else(|_| "127.0.0.1:7860".into());
    let app = btb_server::router(btb_server::AppState::new(cfg).expect("open data dir"));
    let listener = tokio::net::TcpListener::bind(&bind).await.expect("bind");
    println!(
        "btb-server listening on http://{}",
        listener.local_addr().unwrap()
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .unwrap();
}
