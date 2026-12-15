//! Ported provider API tests (matching `tests/test_proxy_api_provider.py`).

use bili_core::net::{
    build_proxy_api_request, build_proxy_api_url, detect_proxy_api_profile, fetch_proxy_api_with,
    mask_proxy_api_url, parse_proxy_api_response, parse_proxy_api_response_text, ProxyApiError,
    ProxyManager,
};
use serde_json::json;
use std::time::Duration;

/// Formats a proxy URL from parts for test assertions.
fn proxy_url(scheme: &str, username: &str, password: &str, host: &str, port: u32) -> String {
    format!("{scheme}://{username}:{password}@{host}:{port}")
}

/// Preserves existing provider query parameters when nothing is blank.
#[test]
fn build_proxy_api_url_preserves_existing_provider_demo_params() {
    let original_url = "https://dps.kdlapi.com/api/getdps/?client_id=demo&signed_value=a%2fb%2b%3d&num=7&format=text&sep=1";
    let url = build_proxy_api_url(original_url, 3, "socks5").unwrap();
    assert_eq!(url, original_url);
}

/// Fills only blank known query parameters for a recognized provider.
#[test]
fn build_proxy_api_url_fills_blank_known_params_only() {
    let url = build_proxy_api_url(
        "http://api.youdaili.com/v1/proxy/get?client_id=&count=&format=&protocol=",
        3,
        "socks5",
    )
    .unwrap();
    assert_eq!(
        url,
        "http://api.youdaili.com/v1/proxy/get?client_id=&count=3&format=json&protocol=socks5"
    );
}

/// Detects all supported provider profiles by host keywords.
#[test]
fn detect_proxy_api_profile_by_common_provider_hosts() {
    let samples = [
        ("http://api.youdaili.com/v1/proxy/get?count=1", "youdaili"),
        ("https://dps.kdlapi.com/api/getdps/?num=1", "kuaidaili"),
        (
            "https://webapi.http.zhimacangku.com/getip?num=1&type=2",
            "zhima",
        ),
        (
            "https://api.xiaoxiangdaili.com/ip/get?cnt=1&wt=json",
            "xiaoxiang",
        ),
        ("http://api.xiequ.cn/VAD/GetIp.aspx?num=1", "xiequ"),
        (
            "https://v2.api.juliangip.com/dynamic/getips?num=1",
            "juliang",
        ),
        ("https://share.proxy.qg.net/get?num=1", "qingguo"),
        ("https://proxy.16yun.cn/api?num=1", "yiniuyun"),
        ("http://tiqu.pyhttp.taolop.com/getflowip?count=1", "pinyi"),
        ("https://taiyang.example.com/api?num=1", "taiyang"),
        ("https://mogumiao.example.com/proxy?num=1", "mogu"),
        ("https://xundaili.example.com/api?num=1", "xundaili"),
        (
            "https://www.zdaye.com/dayProxy/ip/123/demo?count=1",
            "zdaye",
        ),
        ("https://proxy.example.com/api?qty=1", "generic"),
    ];
    for (url, expected_profile) in samples {
        assert_eq!(detect_proxy_api_profile(url).name, expected_profile);
    }
}

/// Adds provider-specific missing parameters for xiaoxiang.
#[test]
fn build_proxy_api_request_adds_profile_specific_missing_params() {
    let request =
        build_proxy_api_request("https://api.xiaoxiangdaili.com/ip/get", 6, "http").unwrap();
    assert_eq!(request.profile.name, "xiaoxiang");
    assert_eq!(
        request.url,
        "https://api.xiaoxiangdaili.com/ip/get?cnt=6&wt=json"
    );
}

/// Does not add parameters for an unknown provider profile.
#[test]
fn build_proxy_api_request_does_not_add_params_for_unknown_provider() {
    let request =
        build_proxy_api_request("https://proxy.example.com/api?client_id=demo", 6, "socks5")
            .unwrap();
    assert_eq!(request.profile.name, "generic");
    assert_eq!(request.url, "https://proxy.example.com/api?client_id=demo");
}

/// Parses a youdaili JSON response as an HTTP proxy.
#[test]
fn parse_youdaili_success_response_as_http_proxy() {
    let payload = json!({
        "code": 0,
        "msg": "OK",
        "data": {
            "count": 1,
            "proxy_list": [{"ip": "8.8.8.8", "port": 12234}]
        }
    });
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(proxies, vec!["http://8.8.8.8:12234"]);
}

/// Parses a youdaili JSON response as a SOCKS5 proxy.
#[test]
fn parse_youdaili_success_response_as_socks_proxy() {
    let payload = json!({
        "code": 0,
        "msg": "OK",
        "data": {
            "proxy_list": [{"ip": "8.8.8.8", "port": 12234}]
        }
    });
    let proxies = parse_proxy_api_response(&payload, "socks5", None).unwrap();
    assert_eq!(proxies, vec!["socks5://8.8.8.8:12234"]);
}

/// Keeps credentials from a standard proxy URL.
#[test]
fn parse_proxy_api_keeps_auth_from_standard_url() {
    let proxy = proxy_url("http", "proxy_user", "proxy_pass", "192.0.2.10", 15674);
    let payload = json!({"code": 0, "data": [proxy]});
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(proxies, vec![proxy]);
}

/// Keeps credentials from `host:port:user:pass` text format.
#[test]
fn parse_proxy_api_keeps_auth_from_host_port_user_pass() {
    let payload = json!({"code": 0, "proxies": ["192.0.2.20:15115:proxy_user:proxy_pass"]});
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(
        proxies,
        vec![proxy_url("http", "proxy_user", "proxy_pass", "192.0.2.20", 15115)]
    );
}

/// Keeps credentials provided as separate object fields.
#[test]
fn parse_proxy_api_keeps_auth_from_object_fields() {
    let payload = json!({
        "code": 0,
        "data": [{
            "host": "192.0.2.30",
            "port": 15115,
            "Authkey": "proxy_user",
            "Authpwd": "proxy_pass",
            "protocol": "http"
        }]
    });
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(
        proxies,
        vec![proxy_url("http", "proxy_user", "proxy_pass", "192.0.2.30", 15115)]
    );
}

/// Merges separate auth fields with a bare proxy field.
#[test]
fn parse_proxy_api_merges_auth_fields_with_proxy_field() {
    let payload = json!({
        "code": 0,
        "data": [{
            "proxy": "192.0.2.40:15115",
            "Username": "proxy_user",
            "Password": "proxy_pass",
            "protocol": "http"
        }]
    });
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(
        proxies,
        vec![proxy_url("http", "proxy_user", "proxy_pass", "192.0.2.40", 15115)]
    );
}

/// Keeps credentials for SOCKS5 URLs.
#[test]
fn parse_proxy_api_keeps_auth_for_socks5_url() {
    let proxy = proxy_url("socks5", "user", "pass", "127.0.0.1", 1080);
    let payload = json!({"code": 0, "data": [proxy]});
    let proxies = parse_proxy_api_response(&payload, "socks5", None).unwrap();
    assert_eq!(proxies, vec![proxy]);
}

/// Extracts proxy lines from plain text responses.
#[test]
fn parse_proxy_api_response_text_extracts_plain_lines() {
    let text = "\n    192.0.2.50:15115\n    192.0.2.51:15116\n    192.0.2.50:15115\n    ";
    let proxies = parse_proxy_api_response_text(text, "http", None).unwrap();
    assert_eq!(
        proxies,
        vec!["http://192.0.2.50:15115", "http://192.0.2.51:15116"]
    );
}

/// Extracts proxy rows from a CSV-like response.
#[test]
fn parse_proxy_api_response_text_extracts_csv_like_rows() {
    let text = "ip,port\n192.0.2.54,15119\n";
    let proxies = parse_proxy_api_response_text(text, "http", None).unwrap();
    assert_eq!(proxies, vec!["http://192.0.2.54:15119"]);
}

/// Walks nested provider payload objects for proxy records.
#[test]
fn parse_proxy_api_response_walks_nested_provider_payloads() {
    let payload = json!({
        "ERRORCODE": "0",
        "RESULT": {"rows": [{"IP": "192.0.2.60", "PORT": "15120"}]}
    });
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(proxies, vec!["http://192.0.2.60:15120"]);
}

/// Accepts a JSON list at the response root.
#[test]
fn parse_proxy_api_response_accepts_json_list_root() {
    let payload = json!([
        {"ip": "192.0.2.61", "port": 15121},
        "192.0.2.62:15122"
    ]);
    let proxies = parse_proxy_api_response(&payload, "socks5", None).unwrap();
    assert_eq!(
        proxies,
        vec!["socks5://192.0.2.61:15121", "socks5://192.0.2.62:15122"]
    );
}

/// Defaults bare proxies to HTTP when protocol is auto.
#[test]
fn parse_proxy_api_response_auto_defaults_bare_proxy_to_http() {
    let payload = json!({
        "code": 0,
        "data": [
            {"ip": "192.0.2.66", "port": 15126},
            "192.0.2.67:15127"
        ]
    });
    let proxies = parse_proxy_api_response(&payload, "auto", None).unwrap();
    assert_eq!(
        proxies,
        vec!["http://192.0.2.66:15126", "http://192.0.2.67:15127"]
    );
}

/// Preserves explicit schemes when protocol is auto.
#[test]
fn parse_proxy_api_response_auto_keeps_explicit_proxy_scheme() {
    let payload = json!({
        "code": 0,
        "data": ["socks5://192.0.2.68:15128", "http://192.0.2.69:15129"]
    });
    let proxies = parse_proxy_api_response(&payload, "auto", None).unwrap();
    assert_eq!(
        proxies,
        vec!["socks5://192.0.2.68:15128", "http://192.0.2.69:15129"]
    );
}

/// Prefers the `server` field over other host keys and keeps TTL metadata.
#[test]
fn parse_proxy_api_response_extracts_more_proxy_fields_and_ttl_metadata() {
    let payload = json!({
        "code": 0,
        "data": [{
            "server": "192.0.2.64:15124",
            "proxy_ip": "198.51.100.64",
            "deadline": "2026-07-07 12:30:00",
            "ttl": 120
        }]
    });
    let proxies = parse_proxy_api_response(&payload, "http", None).unwrap();
    assert_eq!(proxies, vec!["http://192.0.2.64:15124"]);
}

/// Parses XML provider payloads into proxy URLs.
#[test]
fn parse_proxy_api_response_text_accepts_xml_payload() {
    let text = r#"
    <root>
      <code>0</code>
      <data>
        <item>
          <ip>192.0.2.65</ip>
          <port>15125</port>
          <expire_time>2026-07-07 12:30:00</expire_time>
        </item>
      </data>
    </root>
    "#;
    let proxies = parse_proxy_api_response_text(text, "socks5", None).unwrap();
    assert_eq!(proxies, vec!["socks5://192.0.2.65:15125"]);
}

/// Detects failed provider error codes.
#[test]
fn parse_proxy_api_response_detects_provider_failure_codes() {
    let payload = json!({"ERRORCODE": "10055", "ERRORMSG": "提取数量不足"});
    let error = parse_proxy_api_response(&payload, "http", None).unwrap_err();
    assert!(error.to_string().contains("提取数量不足"));
}

/// Treats zdaye code 10001 as success.
#[test]
fn parse_zdaye_success_code_10001_as_success() {
    let payload = json!({
        "code": "10001",
        "msg": "获取成功",
        "data": {"proxy_list": [{"ip": "192.0.2.63", "port": 15123}]}
    });
    let proxies = parse_proxy_api_response(&payload, "http", Some("zdaye")).unwrap();
    assert_eq!(proxies, vec!["http://192.0.2.63:15123"]);
}

/// Fetches and parses plain text response through an injected transport.
#[test]
fn fetch_proxy_api_parses_text_response() {
    let captured = std::cell::RefCell::new((String::new(), Duration::from_secs(0)));
    let result = fetch_proxy_api_with(
        "https://dps.kdlapi.com/api/getdps/?num=2&format=text",
        9,
        "http",
        Some(Duration::from_secs(3)),
        |url, timeout| {
            *captured.borrow_mut() = (url.to_string(), timeout);
            Ok("192.0.2.70:15130\n192.0.2.71:15131".to_string())
        },
    )
    .unwrap();
    let (url, timeout) = captured.into_inner();
    assert_eq!(url, "https://dps.kdlapi.com/api/getdps/?num=2&format=text");
    assert_eq!(timeout, Duration::from_secs(3));
    assert_eq!(
        result.proxies,
        vec!["http://192.0.2.70:15130", "http://192.0.2.71:15131"]
    );
    assert_eq!(
        result.response,
        json!({"raw": "192.0.2.70:15130\n192.0.2.71:15131"})
    );
}

/// Fetched provider results can replace a proxy manager pool.
#[test]
fn fetch_proxy_api_result_can_replace_proxy_manager_pool() {
    let result = fetch_proxy_api_with(
        "http://api.youdaili.com/v1/proxy/get?count=1&format=text",
        1,
        "http",
        None,
        |_url, _timeout| Ok("192.0.2.80:15140\n192.0.2.80:15140\n".to_string()),
    )
    .unwrap();
    let mut manager = ProxyManager::new("none", 2, 180.0).unwrap();
    manager.replace_proxy_list(&result.proxies.join(",")).unwrap();
    assert_eq!(manager.proxy_list, vec!["http://192.0.2.80:15140"]);
    assert_eq!(
        result.proxy_records,
        vec![json!({
            "proxy": "http://192.0.2.80:15140",
            "host": "192.0.2.80",
            "port": "15140",
            "scheme": "http"
        })]
    );
}

/// Masks sensitive query parameters for display.
#[test]
fn mask_proxy_api_url_redacts_sensitive_query_values() {
    assert_eq!(
        mask_proxy_api_url("https://example.com/get?key=&token=&num=2&signature="),
        "https://example.com/get?key=***&token=***&num=2&signature=***"
    );
}

/// Raises an error for failed youdaili responses.
#[test]
fn parse_youdaili_failure_response_raises() {
    let payload = json!({
        "code": 104,
        "msg": "未检索到满足要求的代理IP，请调整筛选条件后再试，或联系客服处理！",
        "data": null
    });
    let result = parse_proxy_api_response(&payload, "http", None);
    assert!(matches!(result, Err(ProxyApiError(_))));
}
