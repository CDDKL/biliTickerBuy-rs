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
    let st = AppState::new(ServerConfig::offline(s.url(), data_dir(name))).unwrap();
    (
        s,
        Api {
            app: router(st),
            rt: tokio::runtime::Runtime::new().unwrap(),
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
    let msgs: Vec<String> = logs
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["message"].as_str().map(String::from))
        .collect();
    assert!(msgs.iter().any(|m| m == "[100009] 库存不足"), "{msgs:?}");
    assert!(logs
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "payment_qr"));
    // the generated config carried the QR-login cookies into createV2
    assert_eq!(
        s.requests_to("/api/ticket/order/createV2")[0].header("cookie"),
        Some("SESSDATA=sess; bili_jct=csrf")
    );
    // seq is strictly increasing
    let seqs: Vec<u64> = logs
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["seq"].as_u64().unwrap())
        .collect();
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
