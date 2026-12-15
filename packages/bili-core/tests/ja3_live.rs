use bili_core::net::{BiliClient, Endpoints};

/// Manually verifies the JA3 TLS 1.3 + H2 path against the live show.bilibili.com host.
#[test]
#[ignore]
fn ja3_live_show_home() {
    let client = BiliClient::new(Endpoints::default());
    let resp = client
        .get("https://show.bilibili.com/")
        .expect("JA3 live request should succeed");
    println!("status={} len={}", resp.status, resp.body.len());
    assert!(resp.status >= 200 && resp.status < 500);
}
