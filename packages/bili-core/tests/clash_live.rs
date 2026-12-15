use bili_core::net::ClashManager;

/// Manually verifies discovery, isolated listeners, and Bilibili probing against a local Clash setup.
#[test]
#[ignore]
fn clash_live_discovers_healthy_listeners() {
    let dir = std::env::temp_dir().join(format!("btb-clash-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let manager = ClashManager::new(dir.clone());
    let pool = manager
        .proxy_pool()
        .expect("local Clash should yield healthy proxies");
    println!("healthy clash proxies: {}", pool.len());
    for url in &pool {
        println!("{url}");
    }
    assert!(!pool.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
