//! `btb-server`: serve the Web UI + local API. Binds 127.0.0.1 unless `BTB_BIND` says otherwise.
#[tokio::main]
async fn main() {
    let cfg = btb_server::ServerConfig::from_env();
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
