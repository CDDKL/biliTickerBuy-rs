use bili_core::net::{BiliClient, Endpoints, HttpError};
use bili_testkit::{MockResponse, MockServer};
use serde_json::json;

fn client(s: &MockServer) -> BiliClient {
    BiliClient::new(Endpoints::all(s.url()))
}

// Port of tests/test_bili_request_rate_limit.py::test_request_raises_rate_limit_error
#[test]
fn request_raises_rate_limit_error() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/api/ticket/order/createV2",
        vec![MockResponse::status(429)],
    );
    let c = client(&s);
    let err = c
        .post_json(
            &format!("{}/api/ticket/order/createV2", c.endpoints.show),
            &json!({}),
        )
        .unwrap_err();
    match err {
        HttpError::RateLimited(r) => {
            assert_eq!(r.status, 429);
        }
        e => panic!("expected rate limit, got {e:?}"),
    }
    assert!(HttpError::RateLimited(bili_core::net::Response {
        status: 429,
        headers: vec![],
        body: String::new()
    })
    .to_string()
    .contains("请求被限流(HTTP 429)"));
}

#[test]
fn sends_cookie_and_json_body() {
    let s = MockServer::start();
    s.mock("POST", "/x", vec![MockResponse::json(json!({"code": 0}))]);
    let c = client(&s);
    c.set_cookie_header("SESSDATA=abc");
    let v = c
        .post_json(&format!("{}/x", s.url()), &json!({"a": 1}))
        .unwrap()
        .json()
        .unwrap();
    assert_eq!(v["code"], 0);
    let r = &s.requests_to("/x")[0];
    assert_eq!(r.header("cookie"), Some("SESSDATA=abc"));
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&r.body).unwrap(),
        json!({"a": 1})
    );
}

#[test]
fn non_json_and_status_errors() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/html",
        vec![MockResponse::text(412, "<html>blocked</html>")],
    );
    let c = client(&s);
    let r = c.get(&format!("{}/html", s.url())).unwrap();
    assert_eq!(r.status, 412);
    assert!(matches!(
        r.json(),
        Err(HttpError::NonJson { status: 412, .. })
    ));
    assert!(matches!(
        c.get(&format!("{}/missing", s.url()))
            .unwrap()
            .error_for_status(),
        Err(HttpError::Status(404))
    ));
}

#[test]
fn transport_error_when_server_absent() {
    // Port 9 on loopback: nothing listens; never leaves the machine.
    let c = BiliClient::new(Endpoints::all("http://127.0.0.1:9"));
    assert!(matches!(
        c.get("http://127.0.0.1:9/"),
        Err(HttpError::Transport(_))
    ));
}

#[test]
fn repeated_headers_are_collected_once_each() {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/c",
        vec![MockResponse::json("{}")
            .header("set-cookie", "a=1")
            .header("set-cookie", "b=2")],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let r = c.get(&format!("{}/c", s.url())).unwrap();
    assert_eq!(r.headers_all("set-cookie"), vec!["a=1", "b=2"]);
}
