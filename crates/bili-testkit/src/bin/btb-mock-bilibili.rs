//! Loopback-only fake of the Bilibili endpoints for browser e2e (Playwright).
//! `btb-mock-bilibili [port]` — scripted: QR poll pending→confirmed, createV2 100009→success.
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn j(v: serde_json::Value) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(v)
}

async fn seq(s: &MockServer, m: &str, p: &str, rs: Vec<ResponseTemplate>) {
    let n = rs.len();
    for (i, r) in rs.into_iter().enumerate() {
        let mut mock = Mock::given(method(m))
            .and(path(p))
            .respond_with(r)
            .with_priority((i + 1) as u8);
        if i + 1 < n {
            mock = mock.up_to_n_times(1);
        }
        mock.mount(s).await;
    }
}

#[tokio::main]
async fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|p| p.parse().ok())
        .unwrap_or(0);
    let listener = std::net::TcpListener::bind(("127.0.0.1", port)).expect("bind 127.0.0.1");
    let s = MockServer::builder().listener(listener).start().await;
    seq(&s, "GET", "/x/web-interface/nav", vec![j(json!({"code": 0, "data": {"isLogin": true, "mid": 10001, "uname": "e2e-user", "face": "", "level_info": {"current_level": 6}}}))]).await;
    seq(&s, "GET", "/x/passport-login/web/qrcode/generate", vec![j(json!({"code": 0, "data": {"url": "https://passport.example/qr?k=KEY", "qrcode_key": "KEY"}}))]).await;
    seq(
        &s,
        "GET",
        "/x/passport-login/web/qrcode/poll",
        vec![
            j(json!({"code": 0, "data": {"code": 86101, "message": "未扫码"}})),
            j(json!({"code": 0, "data": {"code": 0, "message": ""}}))
                .append_header("set-cookie", "SESSDATA=e2e; Path=/")
                .append_header("set-cookie", "bili_jct=csrf; Path=/"),
        ],
    )
    .await;
    seq(&s, "GET", "/api/ticket/project/getV2", vec![j(json!({"errno": 0, "data": {"id": 77, "name": "BW 2026", "hotProject": false, "has_eticket": true,
        "sales_dates": [], "screen_list": [{"id": 5, "name": "Day1", "ticket_list": [{"id": 9, "price": 10000, "desc": "VIP", "clickable": true, "sale_start": "2026-06-01 12:00:00"}]}]}}))]).await;
    seq(
        &s,
        "GET",
        "/api/ticket/linkgoods/list",
        vec![j(json!({"errno": 0, "data": {"list": []}}))],
    )
    .await;
    seq(
        &s,
        "GET",
        "/api/ticket/buyer/list",
        vec![j(
            json!({"errno": 0, "data": {"list": [{"id": 1, "name": "张三", "id_type": 0}]}}),
        )],
    )
    .await;
    seq(&s, "GET", "/api/ticket/addr/list", vec![j(json!({"errno": 0, "data": {"addr_list": [{"id": 3, "name": "张三", "phone": "1", "prov": "上海", "city": "", "area": "", "addr": "x路"}]}}))]).await;
    seq(
        &s,
        "POST",
        "/api/ticket/order/prepare",
        vec![j(
            json!({"errno": 0, "data": {"token": "TOK", "ptoken": "PT"}}),
        )],
    )
    .await;
    seq(
        &s,
        "POST",
        "/api/ticket/order/createV2",
        vec![
            j(json!({"errno": 100009, "msg": ""})),
            j(json!({"errno": 0, "data": {"orderId": 777}})),
        ],
    )
    .await;
    seq(
        &s,
        "GET",
        "/api/ticket/order/getPayParam",
        vec![j(
            json!({"errno": 0, "data": {"code_url": "weixin://pay/777"}}),
        )],
    )
    .await;
    seq(&s, "GET", "/repos/releases", vec![j(json!([{"tag_name": "v9.0.0", "name": "v9.0.0", "html_url": "https://example.invalid/r", "body": "e2e notes", "prerelease": false, "draft": false, "published_at": "2026-10-01T00:00:00Z", "assets": []}]))]).await;
    seq(&s, "POST", "/e2e-bark", vec![j(json!({"code": 200}))]).await;
    println!("mock-bilibili listening on {}", s.uri());
    std::future::pending::<()>().await;
}
