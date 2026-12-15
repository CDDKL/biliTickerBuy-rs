//! API e2e: axum router in-process + wiremock Bilibili on 127.0.0.1. No real network.
use axum::body::Body;
use axum::http::{Request, StatusCode};
use bili_testkit::{MockResponse, MockServer};
use btb_server::{router, AppState, ServerConfig};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::time::Duration;
use tower::ServiceExt;

fn data_dir(name: &str) -> std::path::PathBuf {
    let d =
        std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("btb-server-{name}"));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn bili(s: &MockServer) {
    s.mock("GET", "/x/web-interface/nav", vec![MockResponse::json(json!({"code": 0, "data": {"isLogin": true, "mid": 10001, "uname": "alpha", "face": "", "level_info": {"current_level": 6}}}))]);
    s.mock("GET", "/x/passport-login/web/qrcode/generate", vec![MockResponse::json(json!({"code": 0, "data": {"url": "https://passport.example/qr?k=KEY", "qrcode_key": "KEY"}}))]);
    s.mock(
        "GET",
        "/x/passport-login/web/qrcode/poll",
        vec![
            MockResponse::json(json!({"code": 0, "data": {"code": 86101, "message": "未扫码"}})),
            MockResponse::json(json!({"code": 0, "data": {"code": 0, "message": ""}}))
                .header("set-cookie", "SESSDATA=sess; Path=/")
                .header("set-cookie", "bili_jct=csrf; Path=/"),
        ],
    );
    s.mock("GET", "/api/ticket/project/getV2", vec![MockResponse::json(json!({"errno": 0, "data": {"id": 77, "name": "BW", "hotProject": false, "has_eticket": true,
        "sales_dates": [], "screen_list": [{"id": 5, "name": "Day1", "ticket_list": [{"id": 9, "price": 10000, "desc": "VIP", "clickable": true, "sale_start": "2026-06-01 12:00:00"}]}]}}))]);
    s.mock(
        "GET",
        "/api/ticket/linkgoods/list",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"list": []}}),
        )],
    );
    s.mock(
        "GET",
        "/api/ticket/buyer/list",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"list": [{"id": 1, "name": "张三", "id_type": 0}]}}),
        )],
    );
    s.mock("GET", "/api/ticket/addr/list", vec![MockResponse::json(json!({"errno": 0, "data": {"addr_list": [{"id": 3, "name": "张三", "phone": "1", "prov": "上海", "city": "", "area": "", "addr": "x路"}]}}))]);
    s.mock(
        "POST",
        "/api/ticket/order/prepare",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"token": "TOK", "ptoken": "PT"}}),
        )],
    );
    s.mock(
        "POST",
        "/api/ticket/order/createV2",
        vec![
            MockResponse::json(json!({"errno": 100009, "msg": ""})),
            MockResponse::json(json!({"errno": 0, "data": {"orderId": 777}})),
        ],
    );
    s.mock(
        "GET",
        "/api/ticket/order/getPayParam",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"code_url": "weixin://pay/777"}}),
        )],
    );
    s.mock("GET", "/repos/releases", vec![MockResponse::json(json!([{"tag_name": "v9.0.0", "name": "v9", "html_url": "https://example/r", "body": "notes", "prerelease": false, "draft": false, "published_at": "", "assets": []}]))]);
}

/// The wiremock adapter owns its own runtime, so tests are sync and drive axum on a separate one.
struct Api {
    app: axum::Router,
    rt: tokio::runtime::Runtime,
    state: AppState,
}
impl Api {
    fn call(&self, method: &str, uri: &str, body: Option<Value>) -> (StatusCode, Value) {
        self.rt.block_on(self.call_async(method, uri, body))
    }
    async fn call_async(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let req = Request::builder()
            .method(method)
            .uri(uri)
            .header("content-type", "application/json")
            .body(
                body.map(|b| Body::from(b.to_string()))
                    .unwrap_or_else(Body::empty),
            )
            .unwrap();
        let r = self.app.clone().oneshot(req).await.unwrap();
        let st = r.status();
        let bytes = r.into_body().collect().await.unwrap().to_bytes();
        (st, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }
}

fn setup(name: &str) -> (MockServer, Api) {
    let s = MockServer::start();
    bili(&s);
    let state = AppState::new(ServerConfig::offline(s.url(), data_dir(name))).unwrap();
    (
        s,
        Api {
            app: router(state.clone()),
            rt: tokio::runtime::Runtime::new().unwrap(),
            state,
        },
    )
}

#[test]
fn qr_login_then_config_then_buy_success() {
    let (s, api) = setup("flow");
    assert_eq!(
        api.call("GET", "/api/auth/state", None).1["logged_in"],
        false
    );
    let (st, qr) = api.call("POST", "/api/auth/qr", None);
    assert_eq!(st, StatusCode::OK, "{qr}");
    assert_eq!(qr["qrcode_key"], "KEY");
    let (_, p) = api.call(
        "POST",
        "/api/auth/qr/poll",
        Some(json!({"qrcode_key": "KEY", "timeout_ms": 3000})),
    );
    assert_eq!(p["status"], "confirmed", "{p}");
    let state = api.call("GET", "/api/auth/state", None).1;
    assert_eq!(state["logged_in"], true);
    assert_eq!(state["accounts"][0]["uid"], "10001");

    let (st, ctx) = api.call("GET", "/api/project?input=77", None);
    assert_eq!(st, StatusCode::OK, "{ctx}");
    assert_eq!(ctx["ticket_options"][0]["price"], 10000);
    let (st, g) = api.call("POST", "/api/configs", Some(json!({"project_id": 77, "ticket_index": 0, "buyer_indices": [0], "address_index": 0, "buyer": "张三", "tel": "1"})));
    assert_eq!(st, StatusCode::OK, "{g}");
    assert!(
        g["config"].get("cookies").is_none(),
        "cookies must not leak to the browser"
    );
    assert_eq!(g["identity"], "实名：张三（身份证）");
    let name = g["name"].as_str().unwrap().to_string();
    let list = api.call("GET", "/api/configs", None).1;
    assert_eq!(list[0]["name"], name.as_str());

    let (st, t) = api.call("POST", "/api/tasks", Some(json!({"configs": [name], "interval_ms": 5, "prearm": false, "max_rounds": 3, "notify": false})));
    assert_eq!(st, StatusCode::OK, "{t}");
    let id = t["task_ids"][0].as_u64().unwrap();
    let mut status = String::new();
    for _ in 0..100 {
        status = api.call("GET", "/api/tasks", None).1[0]["status"]
            .as_str()
            .unwrap()
            .to_string();
        if status != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(status, "success");
    let logs = api.call("GET", &format!("/api/logs?task={id}"), None).1;
    let events = logs["events"].as_array().unwrap();
    let msgs: Vec<String> = events
        .iter()
        .filter_map(|e| e["message"].as_str().map(String::from))
        .collect();
    assert!(msgs.iter().any(|m| m == "[100009] 库存不足"), "{msgs:?}");
    assert!(events.iter().any(|e| e["kind"] == "payment_qr"));
    assert_eq!(logs["total"], events.len());
    assert_eq!(logs["has_more"], false);
    // the generated config carried the QR-login cookies into createV2
    assert_eq!(
        s.requests_to("/api/ticket/order/createV2")[0].header("cookie"),
        Some("SESSDATA=sess; bili_jct=csrf")
    );
    // seq is strictly increasing
    let seqs: Vec<u64> = events.iter().map(|e| e["seq"].as_u64().unwrap()).collect();
    assert!(seqs.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn sse_stream_replays_backlog_after_cursor() {
    let (_s, api) = setup("sse");
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess; bili_jct=csrf"})),
    );
    let req = Request::builder()
        .uri("/api/logs/stream?after=0")
        .body(Body::empty())
        .unwrap();
    let frame = api.rt.block_on(async {
        let r = api.app.clone().oneshot(req).await.unwrap();
        assert_eq!(r.headers()["content-type"], "text/event-stream");
        let mut body = r.into_body();
        tokio::time::timeout(Duration::from_secs(2), body.frame())
            .await
            .unwrap()
            .unwrap()
            .unwrap()
    });
    let text = String::from_utf8(frame.into_data().unwrap().to_vec()).unwrap();
    assert!(
        text.contains("event: log") && text.contains("id: "),
        "{text}"
    );
}

#[test]
fn logs_paginate_and_filter_with_totals() {
    let (_s, api) = setup("logs-pages");
    for i in 1..=5 {
        api.state.emit(
            Some(1),
            json!({"kind": "log", "message": format!("task-1-{i}")}),
        );
    }
    api.state
        .emit(Some(2), json!({"kind": "log", "message": "other task"}));

    let (st, latest) = api.call("GET", "/api/logs?task=1&limit=2", None);
    assert_eq!(st, StatusCode::OK, "{latest}");
    assert_eq!(latest["total"], 5);
    assert_eq!(latest["limit"], 2);
    assert_eq!(latest["has_more"], true);
    assert_eq!(latest["capacity"], 5000);
    assert_eq!(latest["latest_seq"], 6);
    assert_eq!(latest["task_ids"], json!([1, 2]));
    let seqs: Vec<u64> = latest["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(seqs, vec![4, 5]);

    let (_, older) = api.call(
        "GET",
        &format!("/api/logs?task=1&limit=2&before={}", seqs[0]),
        None,
    );
    assert_eq!(older["total"], 5);
    assert_eq!(older["has_more"], true);
    let older_seqs: Vec<u64> = older["events"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["seq"].as_u64().unwrap())
        .collect();
    assert_eq!(older_seqs, vec![2, 3]);

    let (_, oldest) = api.call(
        "GET",
        &format!("/api/logs?task=1&limit=2&before={}", older_seqs[0]),
        None,
    );
    assert_eq!(oldest["has_more"], false);
    assert_eq!(oldest["events"].as_array().unwrap().len(), 1);
    assert_eq!(oldest["events"][0]["seq"], 1);

    let (_, searched) = api.call("GET", "/api/logs?text=TASK-1-4&limit=10", None);
    assert_eq!(searched["total"], 1);
    assert_eq!(searched["has_more"], false);
    assert_eq!(searched["events"][0]["seq"], 4);
}

#[test]
fn validation_and_error_paths() {
    let (_s, api) = setup("errors");
    assert_eq!(api.call("POST", "/api/configs", Some(json!({"project_id": 1, "ticket_index": 0, "buyer_indices": [0], "address_index": 0, "buyer": "a", "tel": "1"}))).0, StatusCode::BAD_REQUEST);
    assert_eq!(
        api.call("POST", "/api/tasks", Some(json!({"configs": []})))
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        api.call(
            "POST",
            "/api/tasks",
            Some(json!({"configs": ["missing.json"]}))
        )
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        api.call("GET", "/api/configs/..%2Fcookies.json", None).0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        api.call("GET", "/api/project?input=abc", None).0,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(
        api.call("POST", "/api/auth/cookies", Some(json!({"cookies": ""})))
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        api.call("PUT", "/api/settings", Some(json!({"evil": 1}))).0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        api.call("GET", "/api/errcode/100009", None).1["message"],
        "库存不足"
    );
}

#[test]
fn settings_roundtrip_update_and_time() {
    let (_s, api) = setup("settings");
    let (st, v) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"barkToken": "BT", "notifyRetries": 1})),
    );
    assert_eq!(st, StatusCode::OK, "{v}");
    let g = api.call("GET", "/api/settings", None).1;
    assert_eq!(
        (g["barkToken"].clone(), g["notifyRetries"].clone()),
        (json!("BT"), json!(1))
    );
    let u = api.call("GET", "/api/update", None).1;
    assert_eq!(u["update"]["tag_name"], "v9.0.0", "{u}");
    let t = api.call("POST", "/api/time/sync", None).1;
    assert_eq!(t["source"], "local"); // NTP disabled offline
}

#[test]
fn stop_task_ends_as_stopped() {
    let (s, api) = setup("stop");
    s.mock(
        "POST",
        "/api/ticket/order/createV2",
        vec![MockResponse::json(json!({"errno": 100009, "msg": ""}))],
    );
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess"})),
    );
    api.call("GET", "/api/project?input=77", None);
    let name = api.call("POST", "/api/configs", Some(json!({"project_id": 77, "ticket_index": 0, "buyer_indices": [0], "address_index": 0, "buyer": "张三", "tel": "1"}))).1["name"].as_str().unwrap().to_string();
    let id = api
        .call(
            "POST",
            "/api/tasks",
            Some(json!({"configs": [name], "interval_ms": 20, "prearm": false, "notify": false})),
        )
        .1["task_ids"][0]
        .as_u64()
        .unwrap();
    std::thread::sleep(Duration::from_millis(200));
    api.call("POST", &format!("/api/tasks/{id}/stop"), None);
    let mut status = String::new();
    for _ in 0..100 {
        status = api.call("GET", "/api/tasks", None).1[0]["status"]
            .as_str()
            .unwrap()
            .to_string();
        if status != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(status, "stopped");
}

#[test]
fn settings_reject_invalid_values_without_writing() {
    let (_s, api) = setup("settings-invalid");
    let (st, e) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"notifyRetries": "abc"})),
    );
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(e["error"].as_str().unwrap().contains("设置格式错误"), "{e}");
    assert_eq!(api.call("GET", "/api/settings", None).1["notifyRetries"], 3);
}

#[test]
fn proxy_settings_roundtrip_normalize_and_validate() {
    let (_s, api) = setup("proxy-settings");
    let defaults = api.call("GET", "/api/settings", None).1;
    assert_eq!(defaults["https_proxy"], "");
    assert_eq!(defaults["proxyApiProtocol"], "auto");
    assert_eq!(defaults["proxyIncludeDirect"], true);
    assert_eq!(defaults["h2ConnectionsPerSourceIp"], 3);
    assert_eq!(defaults["clashProxyMaxPorts"], 3);

    let (st, v) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({
            "https_proxy": "http://127.0.0.1:8080\nsocks5://127.0.0.1:1080",
            "proxyApiUrl": "  http://example.invalid/api  ",
            "proxyApiProtocol": "SOCKS5",
            "proxyAssignmentStrategy": "local_fanout",
            "proxyIncludeDirect": false,
            "clashProxyMaxPorts": 5,
            "queueConcurrencyLimit": -3,
            "h2ConnectionsPerSourceIp": 0,
            "refreshIntervalMinCount": 5,
            "refreshIntervalMaxCount": 9,
        })),
    );
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(
        v["https_proxy"],
        "http://127.0.0.1:8080,socks5://127.0.0.1:1080"
    );
    assert_eq!(v["proxyApiUrl"], "http://example.invalid/api");
    assert_eq!(v["proxyApiProtocol"], "socks5");
    assert_eq!(v["proxyAssignmentStrategy"], "local_fanout");
    assert_eq!(v["proxyIncludeDirect"], false);
    assert_eq!(v["clashProxyMaxPorts"], 5);
    assert_eq!(v["queueConcurrencyLimit"], 0);
    assert_eq!(v["h2ConnectionsPerSourceIp"], 1);
    assert_eq!(v["refreshIntervalMinCount"], 5);
    assert_eq!(v["refreshIntervalMaxCount"], 9);

    let g = api.call("GET", "/api/settings", None).1;
    assert_eq!(g["https_proxy"], v["https_proxy"]);
    assert_eq!(g["proxyIncludeDirect"], false);
    assert_eq!(g["clashProxyMaxPorts"], 5);

    let (st, clamped) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"clashProxyMaxPorts": 0})),
    );
    assert_eq!(st, StatusCode::OK, "{clamped}");
    assert_eq!(clamped["clashProxyMaxPorts"], 1);

    let (st, e) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"proxyIncludeDirect": "not-a-bool"})),
    );
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(e["error"].as_str().unwrap().contains("设置格式错误"), "{e}");
    assert_eq!(
        api.call("GET", "/api/settings", None).1["proxyIncludeDirect"],
        false
    );

    let (st, _) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"queueConcurrencyLimit": "abc"})),
    );
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (st, _) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"clashProxyMaxPorts": "abc"})),
    );
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[test]
fn proxy_fetch_stores_pool_and_masked_message() {
    let (s, api) = setup("proxy-fetch");
    s.mock(
        "GET",
        "/proxy-api",
        vec![MockResponse::json(json!({
            "code": 0,
            "data": {
                "proxy_list": [
                    {"ip": "8.8.8.8", "port": 12234},
                    {"ip": "9.9.9.9", "port": 12235}
                ]
            }
        }))],
    );
    let api_url = format!("{}/proxy-api?count=2&format=json&protocol=http", s.url());
    let (st, r) = api.call(
        "POST",
        "/api/proxy/fetch",
        Some(json!({"api_url": api_url, "protocol": "http", "count": 2})),
    );
    assert_eq!(st, StatusCode::OK, "{r}");
    assert_eq!(r["count"], 2);
    assert_eq!(r["proxies"][0], "http://8.8.8.8:12234");
    assert_eq!(r["proxies"][1], "http://9.9.9.9:12235");
    assert!(r["message"].as_str().unwrap().contains("已获取 2 个代理"));
    let g = api.call("GET", "/api/settings", None).1;
    assert_eq!(g["https_proxy"], "http://8.8.8.8:12234,http://9.9.9.9:12235");
    assert_eq!(g["proxyApiUrl"], api_url);
    assert_eq!(g["proxyApiProtocol"], "http");

    let (st, e) = api.call("POST", "/api/proxy/fetch", Some(json!({"api_url": ""})));
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
}

#[test]
fn proxy_test_reports_direct_and_invalid_proxy() {
    let (s, api) = setup("proxy-test");
    s.mock(
        "GET",
        "/x/web-interface/nav",
        vec![MockResponse::json(json!({"code": 0, "data": {"isLogin": false}}))],
    );
    let (st, r) = api.call(
        "POST",
        "/api/proxy/test",
        Some(json!({"proxies": "http://127.0.0.1:1", "timeout": 5})),
    );
    assert_eq!(st, StatusCode::OK, "{r}");
    let results = r["results"].as_array().unwrap();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0]["proxy"], "直连");
    assert_eq!(results[0]["status"], "success");
    assert_eq!(results[1]["status"], "failed");
    assert!(r["output"].as_str().unwrap().contains("代理连通性测试结果:"));
    assert!(r["text"].as_str().unwrap().contains("测试统计: 1/2 个代理可用"));
}

#[test]
fn start_task_rejects_empty_proxy_pool_when_direct_disabled() {
    let s = MockServer::start();
    bili(&s);
    let dir = data_dir("proxy-disabled");
    std::fs::create_dir_all(dir.join("configs")).unwrap();
    std::fs::write(dir.join("configs/a.json"), "{}").unwrap();
    let st = AppState::new(ServerConfig::offline(s.url(), dir)).unwrap();
    let api = Api {
        app: router(st.clone()),
        rt: tokio::runtime::Runtime::new().unwrap(),
        state: st,
    };
    let (status, v) = api.call(
        "PUT",
        "/api/settings",
        Some(json!({"https_proxy": "", "proxyIncludeDirect": false})),
    );
    assert_eq!(status, StatusCode::OK, "{v}");
    let (status, e) = api.call(
        "POST",
        "/api/tasks",
        Some(json!({"configs": ["a.json"], "interval_ms": 5, "notify": false})),
    );
    assert_eq!(status, StatusCode::BAD_REQUEST, "{e}");
    assert!(e["error"].as_str().unwrap().contains("已关闭直连"), "{e}");
}

#[test]
fn proxy_test_without_body_uses_saved_proxy() {
    let (s, api) = setup("proxy-test-saved");
    s.mock(
        "GET",
        "/x/web-interface/nav",
        vec![MockResponse::json(json!({"code": 0, "data": {}}))],
    );
    api.call(
        "PUT",
        "/api/settings",
        Some(json!({"https_proxy": "http://127.0.0.1:1"})),
    );
    let (status, r) = api.call("POST", "/api/proxy/test", None);
    assert_eq!(status, StatusCode::OK, "{r}");
    assert_eq!(r["results"].as_array().unwrap().len(), 2);
}

#[test]
fn draft_task_selects_account_edits_exports_and_deletes() {
    let (_s, api) = setup("draft-task");
    let (st, _) = api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess; bili_jct=csrf"})),
    );
    assert_eq!(st, StatusCode::OK);
    let auth = api.call("GET", "/api/auth/state", None).1;
    assert_eq!(auth["accounts"][0]["uid"], "10001");

    // Selected account drives project/buyer/address lookup without switching accounts.
    assert_eq!(
        api.call("GET", "/api/project?input=77&uid=unknown", None).0,
        StatusCode::BAD_REQUEST
    );
    let (st, ctx) = api.call("GET", "/api/project?input=77&uid=10001", None);
    assert_eq!(st, StatusCode::OK, "{ctx}");
    assert_eq!(ctx["username"], "alpha");
    assert_eq!(ctx["ticket_options"][0]["price"], 10000);

    let draft = json!({
        "account_uid": "10001",
        "project_input": "77",
        "project_id": 77,
        "ticket_index": 0,
        "buyer_indices": [0],
        "address_index": 0,
        "buyer": "张三",
        "tel": "1",
        "time_start": "",
        "interval_ms": 5,
        "retry_limit": 1,
        "prearm": false,
        "max_rounds": 3,
        "notify": false
    });
    let (st, created) = api.call("POST", "/api/tasks", Some(draft.clone()));
    assert_eq!(st, StatusCode::OK, "{created}");
    let id = created["task_ids"][0].as_u64().unwrap();
    assert_eq!(created["task"]["account_uid"], "10001");
    assert_eq!(created["task"]["account_name"], "alpha");
    assert_eq!(created["task"]["project_name"], "BW");
    assert_eq!(created["task"]["buyer"], "张三");
    assert_eq!(created["task"]["use_clash_proxy"], false);

    let mut task = Value::Null;
    for _ in 0..100 {
        task = api.call("GET", "/api/tasks", None).1[0].clone();
        if task["status"] != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(task["status"], "success", "{task}");
    assert_eq!(task["id"], id);

    // Export returns the complete config (cookies included) for the explicit action.
    let (st, cfg) = api.call("GET", &format!("/api/tasks/{id}/config"), None);
    assert_eq!(st, StatusCode::OK, "{cfg}");
    assert_eq!(cfg["buyer"], "张三");
    assert_eq!(cfg["cookies"][0]["value"], "sess");

    // Editing a stopped task regenerates its config and resets it to idle.
    let mut edited = draft.clone();
    edited["buyer"] = json!("李四");
    edited["interval_ms"] = json!(150);
    // Offline tests force no Clash config, so enabling the toggle fails validation
    // instead of spawning/using a host Clash installation.
    edited["use_clash_proxy"] = json!(true);
    let (st, e) = api.call("PUT", &format!("/api/tasks/{id}"), Some(edited.clone()));
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"].as_str().unwrap().contains("未检测到 Clash/Mihomo 配置"),
        "{e}"
    );
    assert_eq!(api.call("GET", "/api/tasks", None).1[0]["use_clash_proxy"], false);
    assert_eq!(api.call("GET", "/api/tasks", None).1[0]["buyer"], "张三");

    edited["use_clash_proxy"] = json!(false);
    let (st, disabled) = api.call("PUT", &format!("/api/tasks/{id}"), Some(edited));
    assert_eq!(st, StatusCode::OK, "{disabled}");
    assert_eq!(disabled["status"], "idle");
    assert_eq!(disabled["buyer"], "李四");
    assert_eq!(disabled["interval_ms"], 150);
    assert_eq!(disabled["use_clash_proxy"], false);
    assert_eq!(disabled["clash_proxy_url"], Value::Null);

    let (st, started) = api.call("POST", &format!("/api/tasks/{id}/start"), None);
    assert_eq!(st, StatusCode::OK, "{started}");
    assert_eq!(started["status"], "running");
    for _ in 0..100 {
        let status = api.call("GET", "/api/tasks", None).1[0]["status"]
            .as_str()
            .unwrap()
            .to_string();
        if status != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(api.call("GET", "/api/tasks", None).1[0]["status"], "success");

    let (st, removed) = api.call("DELETE", &format!("/api/tasks/{id}"), None);
    assert_eq!(st, StatusCode::OK, "{removed}");
    assert_eq!(removed["removed"], id);
    assert_eq!(api.call("GET", "/api/tasks", None).1, json!([]));
    assert_eq!(
        api.call("GET", &format!("/api/tasks/{id}/config"), None).0,
        StatusCode::NOT_FOUND
    );
}

#[test]
fn update_running_task_stops_old_run_and_can_restart() {
    let (s, api) = setup("update-running");
    s.mock(
        "POST",
        "/api/ticket/order/createV2",
        vec![MockResponse::json(json!({"errno": 100009, "msg": ""}))],
    );
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess; bili_jct=csrf"})),
    );
    api.call("GET", "/api/project?input=77&uid=10001", None);
    let draft = json!({
        "account_uid": "10001",
        "project_input": "77",
        "project_id": 77,
        "ticket_index": 0,
        "buyer_indices": [0],
        "address_index": 0,
        "buyer": "张三",
        "tel": "1",
        "time_start": "",
        "interval_ms": 20,
        "retry_limit": 100,
        "prearm": false,
        "notify": false
    });
    let created = api.call("POST", "/api/tasks", Some(draft.clone())).1;
    let id = created["task_ids"][0].as_u64().unwrap();
    std::thread::sleep(Duration::from_millis(150));
    let status = api.call("GET", "/api/tasks", None).1[0]["status"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(status == "running" || status == "queued", "{status}");

    let mut edited = draft.clone();
    edited["buyer"] = json!("李四");
    edited["interval_ms"] = json!(150);
    let (st, updated) = api.call("PUT", &format!("/api/tasks/{id}"), Some(edited.clone()));
    assert_eq!(st, StatusCode::OK, "{updated}");
    assert_eq!(updated["status"], "idle");
    assert_eq!(updated["buyer"], "李四");
    assert_eq!(updated["interval_ms"], 150);

    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(api.call("GET", "/api/tasks", None).1[0]["status"], "idle");

    let (st, started) = api.call("POST", &format!("/api/tasks/{id}/start"), None);
    assert_eq!(st, StatusCode::OK, "{started}");
    assert_eq!(started["status"], "running");
    api.call("POST", &format!("/api/tasks/{id}/stop"), None);
    for _ in 0..100 {
        let current = api.call("GET", "/api/tasks", None).1[0]["status"]
            .as_str()
            .unwrap()
            .to_string();
        if current != "running" && current != "queued" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(api.call("GET", "/api/tasks", None).1[0]["status"], "stopped");
}

#[test]
fn draft_task_validates_selection_and_start_time() {
    let (_s, api) = setup("draft-errors");
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess"})),
    );
    api.call("GET", "/api/project?input=77&uid=10001", None);
    let mut draft = json!({
        "account_uid": "10001",
        "project_input": "77",
        "project_id": 77,
        "ticket_index": 0,
        "buyer_indices": [0],
        "address_index": 0,
        "buyer": "张三",
        "tel": "1",
        "time_start": "",
        "interval_ms": 5,
        "notify": false
    });
    draft["time_start"] = json!("tomorrow");
    let (st, e) = api.call("POST", "/api/tasks", Some(draft.clone()));
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(e["error"].as_str().unwrap().contains("时间格式错误"), "{e}");

    draft["time_start"] = json!("");
    draft["ticket_index"] = json!(99);
    let (st, _) = api.call("POST", "/api/tasks", Some(draft));
    assert_eq!(st, StatusCode::BAD_REQUEST);
}

#[test]
fn draft_task_clash_enable_fails_cleanly_without_clash_config() {
    let (_s, api) = setup("draft-clash-offline");
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess; bili_jct=csrf"})),
    );
    let (st, _) = api.call("GET", "/api/project?input=77&uid=10001", None);
    assert_eq!(st, StatusCode::OK);
    let draft = json!({
        "account_uid": "10001",
        "project_input": "77",
        "project_id": 77,
        "ticket_index": 0,
        "buyer_indices": [0],
        "address_index": 0,
        "buyer": "张三",
        "tel": "1",
        "time_start": "",
        "interval_ms": 5,
        "notify": false,
        "use_clash_proxy": true
    });
    let (st, e) = api.call("POST", "/api/tasks", Some(draft));
    assert_eq!(st, StatusCode::BAD_REQUEST, "{e}");
    assert!(
        e["error"].as_str().unwrap().contains("未检测到 Clash/Mihomo 配置"),
        "{e}"
    );
    assert_eq!(api.call("GET", "/api/tasks", None).1, json!([]));
}

#[test]
fn saved_tasks_survive_server_restart() {
    let s = MockServer::start();
    bili(&s);
    let dir = data_dir("task-restart");
    let state = AppState::new(ServerConfig::offline(s.url(), dir.clone())).unwrap();
    let api = Api {
        app: router(state.clone()),
        rt: tokio::runtime::Runtime::new().unwrap(),
        state,
    };
    api.call(
        "POST",
        "/api/auth/cookies",
        Some(json!({"cookies": "SESSDATA=sess"})),
    );
    api.call("GET", "/api/project?input=77&uid=10001", None);
    let draft = json!({
        "account_uid": "10001",
        "project_input": "77",
        "project_id": 77,
        "ticket_index": 0,
        "buyer_indices": [0],
        "address_index": 0,
        "buyer": "张三",
        "tel": "1",
        "time_start": "",
        "interval_ms": 5,
        "retry_limit": 1,
        "prearm": false,
        "max_rounds": 3,
        "notify": false
    });
    let id = api.call("POST", "/api/tasks", Some(draft)).1["task_ids"][0]
        .as_u64()
        .unwrap();
    for _ in 0..100 {
        let status = api.call("GET", "/api/tasks", None).1[0]["status"]
            .as_str()
            .unwrap()
            .to_string();
        if status != "running" {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    drop(api);

    let restarted_state = AppState::new(ServerConfig::offline(s.url(), dir)).unwrap();
    let restarted = Api {
        app: router(restarted_state.clone()),
        rt: tokio::runtime::Runtime::new().unwrap(),
        state: restarted_state,
    };
    let tasks = restarted.call("GET", "/api/tasks", None).1;
    assert_eq!(tasks[0]["id"], id);
    assert_eq!(tasks[0]["status"], "success");
    assert_eq!(tasks[0]["account_name"], "alpha");
    assert!(tasks[0]["ticket_display"]
        .as_str()
        .unwrap()
        .contains("Day1 - VIP"));
}

/// Builds a `.tar.gz` release archive with a top-level package directory.
fn make_release_tar_gz(tag: &str, platform_key: &str) -> Vec<u8> {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    let root = format!("biliTickerBuy-{tag}-{platform_key}");
    let entries: Vec<(String, &[u8])> = vec![
        (format!("{root}/btb-server"), b"new-server"),
        (format!("{root}/web/index.html"), b"new-index"),
        (format!("{root}/web/assets/app.js"), b"new-js"),
        (format!("{root}/start.sh"), b"new-start"),
        (format!("{root}/README.md"), b"new-readme"),
    ];
    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(encoder);
    for (path, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder.append_data(&mut header, path, data).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// Computes the lowercase hex SHA-256 digest of bytes.
fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(bytes);
    let mut out = String::new();
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Writes an old package-layout install with user config files beside the program.
fn make_install_dir(name: &str) -> std::path::PathBuf {
    let dir = data_dir(name);
    std::fs::create_dir_all(dir.join("web/assets")).unwrap();
    std::fs::create_dir_all(dir.join("configs")).unwrap();
    std::fs::write(dir.join("btb-server"), "old-server").unwrap();
    std::fs::write(dir.join("web/index.html"), "old-index").unwrap();
    std::fs::write(dir.join("web/assets/app.js"), "old-js").unwrap();
    std::fs::write(dir.join("start.sh"), "old-start").unwrap();
    std::fs::write(dir.join("README.md"), "old-readme").unwrap();
    std::fs::write(
        dir.join("config.json"),
        "{\"_default\":{\"1\":{\"key\":\"barkToken\",\"value\":\"KEEP\"}}}",
    )
    .unwrap();
    std::fs::write(dir.join("cookies.json"), "{\"_default\":{}}").unwrap();
    std::fs::write(dir.join("tasks.json"), "[]").unwrap();
    std::fs::write(dir.join("configs/task.json"), "CONFIG").unwrap();
    dir
}

#[test]
fn update_apply_replaces_program_and_keeps_configs() {
    let platform = bili_core::update::Platform::current().unwrap();
    if platform == bili_core::update::Platform::WindowsX86_64 {
        return;
    }
    let archive = make_release_tar_gz("v9.0.0", platform.key());
    let asset_name = platform.asset_name("v9.0.0");
    let s = MockServer::start();
    let install = make_install_dir("update-apply");
    let release = json!([{
        "tag_name": "v9.0.0",
        "name": "v9.0.0",
        "html_url": "https://example.test/v9.0.0",
        "body": "notes",
        "prerelease": false,
        "draft": false,
        "published_at": "",
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{}/update-asset", s.url()),
                "size": archive.len()
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": format!("{}/update-sums", s.url()),
                "size": 1
            }
        ]
    }]);
    s.mock("GET", "/update-releases", vec![MockResponse::json(release)]);
    s.mock(
        "GET",
        "/update-asset",
        vec![MockResponse::bytes(
            "application/octet-stream",
            archive.clone(),
        )],
    );
    let sums = format!("{}  {asset_name}\n", sha256_hex(&archive));
    s.mock("GET", "/update-sums", vec![MockResponse::text(200, sums)]);
    let mut cfg = ServerConfig::offline(s.url(), install.clone());
    cfg.releases_url = format!("{}/update-releases", s.url());
    cfg.update_install_dir = Some(install.clone());
    cfg.update_restart = false;
    let state = AppState::new(cfg).unwrap();
    let config_before = std::fs::read_to_string(install.join("config.json")).unwrap();
    let cookies_before = std::fs::read_to_string(install.join("cookies.json")).unwrap();
    let api = Api {
        app: router(state.clone()),
        rt: tokio::runtime::Runtime::new().unwrap(),
        state,
    };
    let (st, body) = api.call(
        "POST",
        "/api/update/apply",
        Some(json!({"channel": "stable"})),
    );
    assert_eq!(st, StatusCode::OK, "{body}");
    assert_eq!(body["tag_name"], "v9.0.0", "{body}");
    assert_eq!(body["version"], "9.0.0", "{body}");
    assert_eq!(body["restarting"], false, "{body}");
    assert_eq!(
        std::fs::read_to_string(install.join("btb-server")).unwrap(),
        "new-server"
    );
    assert_eq!(
        std::fs::read_to_string(install.join("web/index.html")).unwrap(),
        "new-index"
    );
    assert_eq!(
        std::fs::read_to_string(install.join("start.sh")).unwrap(),
        "new-start"
    );
    assert_eq!(
        std::fs::read_to_string(install.join("config.json")).unwrap(),
        config_before
    );
    assert!(config_before.contains("KEEP"));
    assert_eq!(
        std::fs::read_to_string(install.join("cookies.json")).unwrap(),
        cookies_before
    );
    assert_eq!(
        std::fs::read_to_string(install.join("tasks.json")).unwrap(),
        "[]"
    );
    assert_eq!(
        std::fs::read_to_string(install.join("configs/task.json")).unwrap(),
        "CONFIG"
    );
}

#[test]
fn update_apply_rejects_unsupported_layout() {
    let (_s, api) = setup("update-unsupported");
    let (st, body) = api.call(
        "POST",
        "/api/update/apply",
        Some(json!({"channel": "stable"})),
    );
    assert_eq!(st, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["error"].as_str().unwrap().contains("不支持自动更新"),
        "{body}"
    );
}
