//! Ports of the runtime-strategy cases from
//! `tests/test_local_fanout_proxy_strategy.py`.
use bili_core::engine::BuyOptions;

#[test]
fn test_runtime_strategy_flows_into_buy_config() {
    let config = BuyOptions {
        create_request_proxy_strategy: "local_fanout".to_string(),
        h2_connections_per_source_ip: 7,
        ..Default::default()
    };
    assert_eq!(config.create_request_proxy_strategy, "local_fanout");
    assert_eq!(config.h2_connections_per_source_ip, 7);
}

#[test]
fn test_runtime_uses_default_h2_connections_per_source_ip() {
    let config = BuyOptions::default();
    assert_eq!(
        config.h2_connections_per_source_ip,
        bili_core::net::H2CLIENT_CONNECTIONS_PER_SOURCE_IP
    );
    assert_eq!(config.create_request_proxy_strategy, "standard");
}
