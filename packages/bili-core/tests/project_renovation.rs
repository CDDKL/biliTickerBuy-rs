//! Ports of `tests/test_project_ticket_renovation.py`.

use bili_core::net::{BiliClient, Endpoints};
use bili_core::ticket::{
    extract_project_id, fetch_project_payload_new, fetch_ticket_options,
    normalize_new_project_payload, NEW_PROJECT_DETAIL_PAGE_URL,
};
use bili_testkit::{MockResponse, MockServer};
use serde_json::{json, Value};

/// Builds the ticket renovation API payload used by the reference test.
fn ticket_renovation_payload() -> Value {
    json!({
        "code": 0,
        "success": true,
        "data": {
            "projectId": 1003217,
            "projectName": "新版票务活动",
            "hotProject": true,
            "endTime": 1760000000000i64,
            "salesDates": [{"dateStr": "2026-10-09", "week": "周五"}],
            "skuVenueInfo": {
                "venueName": "测试场馆",
                "addressDetail": "测试路 1 号"
            },
            "screenList": [{
                "screenId": 345,
                "screenName": "2026-10-09 19:00",
                "startTime": 1760000000000i64,
                "expressFee": 0,
                "ticketList": [{
                    "skuId": 456,
                    "skuName": "VIP 票",
                    "price": 12800,
                    "saleStart": "2026-08-01 12:00:00",
                    "saleFlagNumber": 101,
                    "canClick": false
                }]
            }]
        }
    })
}

/// Builds a mock server serving link-goods list (empty) and the renovation
/// payload, plus a client aimed at it.
fn renovation_server() -> (MockServer, BiliClient) {
    let server = MockServer::start();
    server.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(ticket_renovation_payload())],
    );
    server.mock(
        "GET",
        "/api/ticket/linkgoods/list",
        vec![MockResponse::json(json!({"data": {"list": []}}))],
    );
    let client = BiliClient::new(Endpoints::all(server.url()));
    (server, client)
}

/// Extracts the project id from a ticket renovation link.
#[test]
fn ticket_renovation_link_extracts_project_id() {
    assert_eq!(
        extract_project_id(
            "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?bilibiliappTest=&id=1003217"
        ),
        Ok(1003217)
    );
}

/// Sends the expected headers/body and normalizes camelCase ticket fields.
#[test]
fn new_ticket_renovation_payload_normalizes_camel_case_ticket_fields() {
    let (server, client) = renovation_server();
    let payload = fetch_project_payload_new(&client, 1003217).unwrap();

    let requests = server.requests_to("/mall-search-items/items_detail/info");
    assert_eq!(requests.len(), 1);
    let req = &requests[0];
    assert_eq!(req.method, "POST");
    assert_eq!(
        req.header("origin"),
        Some("https://mall.bilibili.com")
    );
    let expected_referer = format!(
        "{NEW_PROJECT_DETAIL_PAGE_URL}?bilibiliappTest=&id=1003217"
    );
    assert_eq!(req.header("referer"), Some(expected_referer.as_str()));
    assert_eq!(
        serde_json::from_str::<Value>(&req.body).unwrap(),
        json!({"itemsId": 1003217, "itemsDetailPageType": 3})
    );

    assert_eq!(payload["name"], "新版票务活动");
    assert_eq!(
        payload["sales_dates"],
        json!([{"dateStr": "2026-10-09", "week": "周五", "date": "2026-10-09"}])
    );
    assert_eq!(
        payload["venue_info"],
        json!({
            "venueName": "测试场馆",
            "addressDetail": "测试路 1 号",
            "name": "测试场馆",
            "address_detail": "测试路 1 号"
        })
    );
    assert_eq!(payload["start_time"], 1760000000);
    assert_eq!(payload["end_time"], 1760000000);
    assert_eq!(
        payload["screen_list"],
        json!([{
            "screenId": 345,
            "screenName": "2026-10-09 19:00",
            "startTime": 1760000000000i64,
            "expressFee": 0,
            "ticketList": [{
                "skuId": 456,
                "skuName": "VIP 票",
                "price": 12800,
                "saleStart": "2026-08-01 12:00:00",
                "saleFlagNumber": 101,
                "canClick": false
            }],
            "id": 345,
            "name": "2026-10-09 19:00",
            "project_id": 1003217,
            "express_fee": 0,
            "start_time": 1760000000,
            "start_time_str": "",
            "ticket_list": [{
                "skuId": 456,
                "skuName": "VIP 票",
                "price": 12800,
                "saleStart": "2026-08-01 12:00:00",
                "saleFlagNumber": 101,
                "canClick": false,
                "id": 456,
                "desc": "VIP 票",
                "sale_start": "2026-08-01 12:00:00",
                "project_id": 1003217,
                "screen_id": 345,
                "screen_name": "2026-10-09 19:00",
                "sale_flag_number": 101,
                "clickable": false
            }]
        }])
    );
}

/// Produces a buildable ticket option from the normalized renovation payload.
#[test]
fn new_ticket_renovation_ticket_list_produces_order_option() {
    let (server, client) = renovation_server();
    let payload = fetch_project_payload_new(&client, 1003217).unwrap();
    let options = fetch_ticket_options(&client, &payload, None).unwrap();
    assert_eq!(options.len(), 1);
    let option = &options[0];
    assert_eq!(option["id"], 456);
    assert_eq!(option["project_id"], 1003217);
    assert_eq!(option["screen_id"], 345);
    assert_eq!(option["price"], 12800);
    assert_eq!(option["sale_status"], "未开始");
    assert_eq!(
        option["display"],
        "2026-10-09 19:00 - VIP 票 - ￥128.0 - 未开始 - 【起售时间：2026-08-01 12:00:00】"
    );
    let _ = server;
}

/// Falls back to the old API when the new mall endpoint fails.
#[test]
fn fetch_project_falls_back_to_old_api() {
    let server = MockServer::start();
    server.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(
            json!({"code": 100400, "msg": "new unavailable"}),
        )],
    );
    server.mock(
        "GET",
        "/api/ticket/project/getV2",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"id": 77, "name": "旧接口活动"}}),
        )],
    );
    let client = BiliClient::new(Endpoints::all(server.url()));
    let payload = bili_core::ticket::fetch_project(&client, 77).unwrap();
    assert_eq!(payload["name"], "旧接口活动");
    assert_eq!(payload["id"], 77);
}

/// Reports both new and old errors when neither endpoint works.
#[test]
fn fetch_project_reports_both_errors() {
    let server = MockServer::start();
    server.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(
            json!({"code": 1, "msg": "new failed"}),
        )],
    );
    server.mock(
        "GET",
        "/api/ticket/project/getV2",
        vec![MockResponse::json(
            json!({"errno": 2, "msg": "old failed"}),
        )],
    );
    let client = BiliClient::new(Endpoints::all(server.url()));
    let err = bili_core::ticket::fetch_project(&client, 77).unwrap_err();
    assert!(err.contains("new=new failed"));
    assert!(err.contains("old=old failed"));
}

/// Normalizes simple scalar salesDates and missing venue info defaults.
#[test]
fn normalization_handles_scalar_dates_and_missing_venue() {
    let payload = json!({
        "itemsId": 5,
        "projectName": "演出",
        "screenList": [{
            "id": 1,
            "name": "场次",
            "start_time": 100,
            "ticket_list": [{"price": 100, "canClick": 1, "saleFlag": {"number": 6}}]
        }],
        "salesDates": ["2026-01-01", ""]
    });
    let normalized = normalize_new_project_payload(&payload, 5).unwrap();
    assert_eq!(normalized["id"], 5);
    assert_eq!(normalized["sales_dates"], json!([{"date": "2026-01-01"}]));
    assert_eq!(normalized["venue_info"], json!({"name": "", "address_detail": ""}));
    assert_eq!(normalized["start_time"], 100);
    assert_eq!(normalized["end_time"], 100);
    assert_eq!(normalized["has_eticket"], true);
    let ticket = &normalized["screen_list"][0]["ticket_list"][0];
    assert_eq!(ticket["sale_flag_number"], 6);
    assert_eq!(ticket["clickable"], true);
}
