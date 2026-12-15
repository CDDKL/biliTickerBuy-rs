//! Proxy connectivity test and provider-fetch routes.
use crate::error::{bad, blocking, upstream, ApiError, ApiResult};
use crate::services::settings::{misc_i64, misc_string};
use crate::state::AppState;
use axum::extract::State;
use axum::routing::post;
use axum::{Json, Router};
use bili_core::net::{fetch_proxy_api, mask_proxy_api_url, ProxyTester};
use serde_json::{json, Value};

/// Registers the proxy-related API routes.
pub(super) fn routes() -> Router<AppState> {
    Router::new()
        .route("/proxy/test", post(proxy_test))
        .route("/proxy/fetch", post(proxy_fetch))
}

/// Parses an optional JSON request body, treating an empty body as null.
fn parse_optional_json_body(body: &[u8]) -> Result<Value, ApiError> {
    if body.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Value::Null);
    }
    serde_json::from_slice(body).map_err(|e| bad(format!("请求体格式错误：{e}")))
}

/// Extracts proxy input from a JSON request body, supporting strings and arrays.
fn proxy_input_from_body(b: &Value, fallback: &str) -> String {
    for key in ["proxies", "proxy", "proxy_string", "proxyString"] {
        if let Some(v) = b.get(key) {
            if let Some(text) = v.as_str() {
                if !text.trim().is_empty() {
                    return bili_core::engine::normalize_proxy_text(text);
                }
            } else if let Some(items) = v.as_array() {
                let joined = items
                    .iter()
                    .filter_map(|x| x.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                if !joined.trim().is_empty() {
                    return bili_core::engine::normalize_proxy_text(&joined);
                }
            }
        }
    }
    bili_core::engine::normalize_proxy_text(fallback)
}

/// Tests proxy connectivity and returns per-proxy results plus formatted text.
async fn proxy_test(State(s): State<AppState>, body: axum::body::Bytes) -> ApiResult {
    let b = parse_optional_json_body(&body)?;
    blocking(move || {
        let stored_proxy = misc_string(&s, "https_proxy");
        let mut proxy_string = proxy_input_from_body(&b, &stored_proxy);
        if proxy_string.trim().is_empty() {
            proxy_string = "none".to_string();
        }
        let timeout = match b.get("timeout") {
            None | Some(Value::Null) => 10,
            Some(v) => v
                .as_i64()
                .or_else(|| v.as_u64().and_then(|n| i64::try_from(n).ok()))
                .ok_or_else(|| bad("设置格式错误：timeout 需要整数"))?
                .clamp(5, 60),
        } as u64;
        let api_base = s.0.cfg.endpoints.api.trim_end_matches('/').to_string();
        let nav_url = format!("{api_base}/x/web-interface/nav");
        let resolve_ip_info = api_base == "https://api.bilibili.com";
        let tester = ProxyTester::with_options(timeout, nav_url, resolve_ip_info);
        let results = tester.test_proxy_list(&proxy_string, 5);
        let output = ProxyTester::format_test_results(&results);
        Ok(Json(json!({
            "results": results,
            "output": output,
            "result": output,
            "text": output,
        })))
    })
    .await
}

/// Fetches a fresh proxy list from the configured provider API and stores it in settings.
async fn proxy_fetch(State(s): State<AppState>, body: axum::body::Bytes) -> ApiResult {
    let b = parse_optional_json_body(&body)?;
    blocking(move || {
        let api_url = b
            .get("api_url")
            .or_else(|| b.get("apiUrl"))
            .or_else(|| b.get("proxy_api_url"))
            .or_else(|| b.get("proxyApiUrl"))
            .or_else(|| b.get("url"))
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| misc_string(&s, "proxyApiUrl"));
        let api_url = api_url.trim().to_string();
        if api_url.is_empty() {
            return Err(bad("代理 API 地址不能为空"));
        }
        let protocol_choice = b
            .get("protocol")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| misc_string(&s, "proxyApiProtocol"));
        let protocol = bili_core::engine::normalize_protocol_choice(&protocol_choice);
        let mut count = b.get("count").and_then(|v| v.as_i64()).unwrap_or(0);
        if count <= 0 {
            count = misc_i64(&s, "queueConcurrencyLimit");
        }
        if count <= 0 {
            let current = bili_core::engine::split_proxy_lines(&misc_string(&s, "https_proxy"));
            count = current.len().max(1) as i64;
        }
        s.0.settings
            .insert("proxyApiUrl", json!(api_url))
            .map_err(upstream)?;
        s.0.settings
            .insert("proxyApiProtocol", json!(protocol))
            .map_err(upstream)?;
        let result =
            fetch_proxy_api(&api_url, count, &protocol, None).map_err(|e| upstream(e.0))?;
        if result.proxies.is_empty() {
            return Err(upstream("代理 API 返回成功，但没有解析到代理 IP 和端口"));
        }
        let proxy_string = result.proxies.join(",");
        let proxies_text = result.proxies.join("\n");
        let masked = mask_proxy_api_url(&api_url);
        s.0.settings
            .insert("https_proxy", json!(proxy_string))
            .map_err(upstream)?;
        let message = format!("✅ 已获取 {} 个代理\nAPI: {}", result.proxies.len(), masked);
        Ok(Json(json!({
            "proxies": result.proxies,
            "count": result.proxies.len(),
            "proxy_string": proxy_string,
            "text": proxies_text,
            "masked_api_url": masked,
            "message": message,
            "result": message,
        })))
    })
    .await
}
