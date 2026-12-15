//! Tests for proxy pool parsing, masking, cooldown state and backoff.

use bili_core::net::{
    build_task_proxy_list, ProxyBackoff, ProxyManager, ProxyStateRegistry, ProxyTestResult,
    ProxyTester,
};
use serde_json::json;

/// Parses proxy strings, normalizes direct markers and deduplicates.
#[test]
fn parse_proxy_list_normalizes_and_deduplicates() {
    assert_eq!(
        ProxyManager::parse_proxy_list(
            Some("http://a:1, none, http://b:2, DIRECT, http://A:1"),
            false
        ),
        vec!["http://a:1", "none", "http://b:2"]
    );
    assert_eq!(
        ProxyManager::parse_proxy_list(Some("http://a:1"), true),
        vec!["none", "http://a:1"]
    );
    assert!(ProxyManager::parse_proxy_list(None, false).is_empty());
    assert!(ProxyManager::new("", 2, 180.0).is_err());
}

/// Masks proxy credentials and preserves host:port.
#[test]
fn mask_proxy_value_and_string() {
    assert_eq!(ProxyManager::mask_proxy_value("none"), "直连");
    assert_eq!(ProxyManager::mask_proxy_value("direct"), "直连");
    assert_eq!(
        ProxyManager::mask_proxy_value("http://user:pass@127.0.0.1:8080"),
        "http://***:***@127.0.0.1:8080"
    );
    assert_eq!(
        ProxyManager::mask_proxy_string(Some("none,http://user:pass@127.0.0.1:8080")),
        "直连,http://***:***@127.0.0.1:8080"
    );
}

/// Applies cooldown after reaching the failure threshold and rotates away.
#[test]
fn registry_applies_cooldown_and_rotation() {
    let proxies = vec!["http://a:1".to_string(), "http://b:2".to_string()];
    let mut registry =
        ProxyStateRegistry::new(&proxies, |p| p.to_string(), 2, 45.0, 180.0);
    assert!(!registry.record_current_failure_at("err1", 100.0));
    assert!(registry.record_current_failure_at("err2", 101.0));
    assert!(!registry.is_current_available(Some(102.0)));
    assert_eq!(registry.available_count(Some(102.0)), 1);
    assert!(registry.switch_to_next_available());
    assert_eq!(registry.current_index, 1);
    assert_eq!(registry.current_display_name(), "http://b:2");
    // Failure window trims old failures and allows recovery after cooldown.
    assert!(registry.is_current_available(Some(282.0)));
    assert!(registry.current_status_text().contains("可用 2/2"));
}

/// Backoff grows exponentially, caps at maximum and notifies once.
#[test]
fn backoff_grows_and_notifies_once() {
    let mut backoff = ProxyBackoff::new(30, 2.0, 600);
    assert_eq!(backoff.next_delay_seconds(), 30);
    assert_eq!(backoff.next_delay_seconds(), 60);
    assert_eq!(backoff.next_delay_seconds(), 120);
    assert!(backoff.should_notify());
    assert!(!backoff.should_notify());
    for _ in 0..10 {
        backoff.next_delay_seconds();
    }
    assert_eq!(backoff.next_delay_seconds(), 600);
    backoff.reset();
    assert_eq!(backoff.next_delay_seconds(), 30);
    assert!(backoff.should_notify());
}

/// Validates proxy schemes and rejects malformed entries.
#[test]
fn tester_rejects_invalid_proxy_format() {
    let tester = ProxyTester::new(1);
    assert!(!ProxyTester::validate_proxy_format("127.0.0.1:8080"));
    assert!(!ProxyTester::validate_proxy_format("http://127.0.0.1"));
    assert!(ProxyTester::validate_proxy_format("http://127.0.0.1:8080"));
    let result = tester.test_single_proxy("ftp://127.0.0.1:21");
    assert_eq!(result.status, "failed");
    assert_eq!(result.error.as_deref(), Some("代理格式无效"));
    assert_eq!(result.proxy, "ftp://127.0.0.1:21");
    let masked = tester.test_single_proxy("http://user:pass@127.0.0.1:8080");
    assert_eq!(masked.proxy, "http://***:***@127.0.0.1:8080");
}

/// Formats success, partial and failure test results into readable text.
#[test]
fn format_test_results_matches_reference_layout() {
    let results = vec![
        ProxyTestResult {
            proxy: "直连".into(),
            status: "success".into(),
            response_time: Some(12.5),
            error: None,
            ip_info: Some("1.2.3.4 (上海, 电信), 数据来源: api.bilibili.com".into()),
        },
        ProxyTestResult {
            proxy: "http://***:***@127.0.0.1:8080".into(),
            status: "failed".into(),
            response_time: None,
            error: Some("连接超时 (>10s)".into()),
            ip_info: None,
        },
    ];
    let text = ProxyTester::format_test_results(&results);
    assert!(text.contains("代理连通性测试结果:"));
    assert!(text.contains("✅ [1] 直连"));
    assert!(text.contains("响应时间: 12.5ms"));
    assert!(text.contains("出口IP: 1.2.3.4"));
    assert!(text.contains("❌ [2] http://***:***@127.0.0.1:8080"));
    assert!(text.contains("错误: 连接超时 (>10s)"));
    assert!(text.contains("测试统计: 1/2 个代理可用"));
}

/// Serializes a tester result into the API JSON shape.
#[test]
fn test_result_serializes_expected_fields() {
    let result = ProxyTestResult {
        proxy: "直连".into(),
        status: "success".into(),
        response_time: Some(1.0),
        error: None,
        ip_info: None,
    };
    assert_eq!(
        serde_json::to_value(&result).unwrap(),
        json!({
            "proxy": "直连",
            "status": "success",
            "response_time": 1.0,
            "error": null,
            "ip_info": null
        })
    );
}

/// Ports of `test_local_fanout_proxy_strategy.py` task proxy-list helpers.
#[test]
fn test_task_proxy_list_includes_direct_when_enabled() {
    assert_eq!(
        build_task_proxy_list(
            Some("http://127.0.0.1:18080,http://127.0.0.1:28080"),
            true
        ),
        vec!["none", "http://127.0.0.1:18080", "http://127.0.0.1:28080"]
    );
}

#[test]
fn test_task_proxy_list_excludes_direct_when_disabled() {
    assert_eq!(
        build_task_proxy_list(
            Some("none,http://127.0.0.1:18080,direct,http://127.0.0.1:28080"),
            false
        ),
        vec!["http://127.0.0.1:18080", "http://127.0.0.1:28080"]
    );
}

#[test]
fn test_task_proxy_list_can_require_configured_proxy() {
    assert!(build_task_proxy_list(Some(""), false).is_empty());
}
