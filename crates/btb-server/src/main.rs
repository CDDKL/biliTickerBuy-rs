//! `btb-server`: serve the Web UI + local API. Binds 127.0.0.1 unless `BTB_BIND` says otherwise.
use std::path::PathBuf;
use std::time::Duration;
use tokio::net::TcpListener;

/// Default listen address before probing for a free port.
const DEFAULT_BIND: &str = "127.0.0.1:7860";

/// Maximum number of consecutive ports to probe when the requested port is busy.
const MAX_PORT_PROBES: u16 = 100;

/// Splits a `host:port` listen string into host and starting port.
fn parse_bind(value: &str) -> Option<(String, u16)> {
    let (host, port) = value.trim().rsplit_once(':')?;
    let port: u16 = port.parse().ok()?;
    if host.is_empty() {
        return None;
    }
    Some((host.to_string(), port))
}

/// Binds the requested host/port, incrementing the port while it is already in use.
async fn bind_with_fallback(host: &str, base_port: u16) -> std::io::Result<TcpListener> {
    let mut port = base_port;
    for _ in 0..=MAX_PORT_PROBES {
        let addr = format!("{host}:{port}");
        match TcpListener::bind(&addr).await {
            Ok(listener) => return Ok(listener),
            Err(error) if error.kind() == std::io::ErrorKind::AddrInUse && port < u16::MAX => {
                port += 1;
            }
            Err(error) => return Err(error),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AddrInUse,
        format!("no free port found starting at {host}:{base_port}"),
    ))
}

/// Waits for the previous server process to release `host:port`, then binds it.
async fn bind_when_free(
    host: &str,
    port: u16,
    timeout: Duration,
) -> std::io::Result<TcpListener> {
    let addr = format!("{host}:{port}");
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        match TcpListener::bind(&addr).await {
            Ok(listener) => return Ok(listener),
            Err(error)
                if error.kind() == std::io::ErrorKind::AddrInUse
                    && tokio::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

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

/// Starts the local axum server with graceful Ctrl-C and self-update shutdown.
#[tokio::main]
async fn main() {
    let restart = std::env::args().any(|arg| arg == "--restart");
    let mut cfg = btb_server::ServerConfig::from_env();
    if cfg.web_dist.is_none() {
        cfg.web_dist = bundled_web_dist();
    }
    let bind = std::env::var("BTB_BIND").unwrap_or_else(|_| DEFAULT_BIND.into());
    let (host, base_port) = parse_bind(&bind).unwrap_or_else(|| {
        panic!("invalid BTB_BIND value `{bind}`; expected host:port such as 127.0.0.1:7860")
    });
    let state = btb_server::AppState::new(cfg).expect("open data dir");
    let app = btb_server::router(state.clone());
    let listener = if restart {
        bind_when_free(&host, base_port, Duration::from_secs(20))
            .await
            .unwrap_or_else(|e| panic!("bind {host}:{base_port} after restart: {e}"))
    } else {
        bind_with_fallback(&host, base_port)
            .await
            .unwrap_or_else(|e| panic!("bind {host}:{base_port}: {e}"))
    };
    state.set_listen_addr(listener.local_addr().unwrap().to_string());
    println!(
        "btb-server listening on http://{}",
        listener.local_addr().unwrap()
    );
    let shutdown_state = state;
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = shutdown_state.wait_shutdown() => {}
            }
        })
        .await
        .unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parses valid IPv4 and bracketed IPv6 bind strings.
    #[test]
    fn parse_bind_accepts_host_and_port() {
        assert_eq!(
            parse_bind("127.0.0.1:7860"),
            Some(("127.0.0.1".to_string(), 7860))
        );
        assert_eq!(parse_bind("[::1]:7860"), Some(("[::1]".to_string(), 7860)));
        assert_eq!(parse_bind("missing-port"), None);
    }

    /// Skips a busy port and binds the next available one.
    #[tokio::test]
    async fn bind_with_fallback_increments_when_busy() {
        let occupied = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let busy_port = occupied.local_addr().unwrap().port();
        let listener = bind_with_fallback("127.0.0.1", busy_port).await.unwrap();
        let bound = listener.local_addr().unwrap().port();
        assert!(bound > busy_port);
    }
}
