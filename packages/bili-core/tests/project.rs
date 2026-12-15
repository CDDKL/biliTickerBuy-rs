//! Ports of tests/test_link_goods.py and test_go_ticket_preview.py + extras (wiremock on 127.0.0.1).
use bili_core::net::{BiliClient, Endpoints};
use bili_core::ticket::*;
use bili_testkit::{MockResponse, MockServer};
use serde_json::{json, Value};

fn screen() -> Value {
    json!({"id": 1024355, "name": "2026/10/03  9:00—17:00", "start_time": 1790989200, "sale_start": 1788080400,
        "ticket_list": [{"id": 932296, "price": 990, "desc": "纸老虎签售票", "sale_start": "Sun Aug 30 17:00:00 CST 2026", "sale_flag_number": 4}]})
}
fn link_server() -> (MockServer, BiliClient) {
    let s = MockServer::start();
    s.mock(
        "GET",
        "/api/ticket/linkgoods/list",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"list": [{"id": 1}, {"id": 3049}]}}),
        )],
    );
    // link_id=1 is broken (404 + non-JSON); link_id=3049 is valid — wiremock matches path only, so
    // serve them in request order.
    s.mock(
        "GET",
        "/api/ticket/linkgoods/detail",
        vec![
            MockResponse::text(500, "removed"),
            MockResponse::json(
                json!({"errno": 0, "data": {"item_id": 1005095, "specs_list": [screen()]}}),
            ),
        ],
    );
    s.mock(
        "GET",
        "/api/ticket/project/infoByDate",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"screen_list": []}}),
        )],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    (s, c)
}

#[test]
fn one_bad_entry_does_not_hide_guests_and_sale_time_is_normalized() {
    let (_s, c) = link_server();
    let screens = merge_link_goods(&c, &[], 1004484);
    assert_eq!(screens.len(), 1);
    assert_eq!(screens[0]["project_id"], 1005095);
    assert_eq!(screens[0]["link_id"], 3049);
    assert_eq!(
        screens[0]["ticket_list"][0]["sale_start"],
        "2026-08-30 17:00:00"
    );
}

#[test]
fn interface_date_selection_retains_child_project_and_link() {
    let payload =
        json!({"id": 1004484, "hotProject": false, "has_eticket": true, "screen_list": []});
    let (_s, c) = link_server();
    let opts = fetch_ticket_options(&c, &payload, Some("2026-10-03")).unwrap();
    assert_eq!(opts.len(), 1);
    let t = &opts[0];
    assert_eq!(
        (
            t["project_id"].clone(),
            t["screen_id"].clone(),
            t["id"].clone(),
            t["link_id"].clone()
        ),
        (json!(1005095), json!(1024355), json!(932296), json!(3049))
    );
    assert_eq!(t["price"], 990);
    assert_eq!(t["sale_status"], "售罄");
    let (_s2, c2) = link_server();
    assert!(fetch_ticket_options(&c2, &payload, Some("2026-10-02"))
        .unwrap()
        .is_empty());
}

#[test]
fn missing_sale_start_uses_beijing_screen_timestamp() {
    assert_eq!(
        normalize_link_sale_start(&json!({}), &screen()),
        "2026-08-30 17:00:00"
    );
}

#[test]
fn all_dates_keeps_guest_options() {
    let (_s, c) = link_server();
    let payload = json!({"id": 1004484, "screen_list": []});
    let opts = fetch_ticket_options(&c, &payload, Some("全部日期")).unwrap();
    assert_eq!(opts[0]["link_id"], 3049);
}

fn ctx_with(option: Value) -> PurchaseContext {
    PurchaseContext {
        project_id: 1004484,
        project_name: "重庆梦想".into(),
        username: "TEST".into(),
        ticket_options: vec![option],
        buyers: vec![json!({"name": "TEST", "personal_id": "TEST-ONLY"})],
        addresses: vec![
            json!({"name": "TEST", "phone": "000", "id": 1, "prov": "", "city": "", "area": "", "addr": "TEST"}),
        ],
        ..Default::default()
    }
}
fn sel() -> Selection {
    Selection {
        ticket_index: 0,
        buyer_indices: vec![0],
        address_index: 0,
        buyer: "TEST".into(),
        tel: "000".into(),
        phone: None,
    }
}

#[test]
fn web_config_generation_preserves_guest_ids_and_time() {
    let (_s, c) = link_server();
    let option = fetch_ticket_options(
        &c,
        &json!({"id": 1004484, "hotProject": false, "has_eticket": true}),
        Some("2026-10-03"),
    )
    .unwrap()
    .remove(0);
    let cfg = build_ticket_config(
        &ctx_with(option),
        &sel(),
        &[bili_core::auth::Cookie {
            name: "test".into(),
            value: "fake".into(),
        }],
    )
    .unwrap();
    assert_eq!(
        (
            cfg["project_id"].clone(),
            cfg["screen_id"].clone(),
            cfg["sku_id"].clone(),
            cfg["link_id"].clone()
        ),
        (json!(1005095), json!(1024355), json!(932296), json!(3049))
    );
    assert_eq!(cfg["sale_start"], "2026-08-30 17:00:00");
    assert_eq!(cfg["pay_money"], 990);
    assert_eq!(cfg["deliver_info"]["addr"], "TEST");
    assert_eq!(cfg["cookies"], json!([{"name": "test", "value": "fake"}]));
}

#[test]
fn guest_config_reaches_order_payload_without_parent_id_substitution() {
    let cfg = json!({"project_id": 1005095, "screen_id": 1024355, "sku_id": 932296, "link_id": 3049, "count": 1, "pay_money": 990, "sale_start": "2026-08-30 17:00:00", "buyer_info": []});
    assert_eq!(
        bili_core::engine::helpers::parse_beijing_time(cfg["sale_start"].as_str().unwrap())
            .map(|t| (t + 8 * 3600) % 86400 / 3600),
        Some(17)
    );
    assert_eq!(
        bili_core::engine::helpers::build_token_payload(cfg.as_object().unwrap())["project_id"],
        1005095
    );
    let (url, p) = bili_core::engine::helpers::prepare_create_request(
        "http://h",
        cfg.as_object().unwrap(),
        "TEST",
        0,
        "TEST",
        None,
    );
    assert!(url.contains("project_id=1005095"));
    assert_eq!(p["link_id"], 3049);
    assert_eq!(p["sku_id"], 932296);
}

#[test]
fn ticket_preview_appends_buyer_document_type() {
    let line = buyer_identity_line(
        &json!({"detail": "测试票档", "buyer_info": [{"name": "张三", "id_type": 0}, {"name": "李四", "id_type": 1}]}),
    );
    assert!(line.contains("实名：张三（身份证）、李四（护照）"));
}

// ---- supplementary ----
#[test]
fn project_id_extraction_and_validation_errors() {
    assert_eq!(extract_project_id("1002606"), Ok(1002606));
    assert_eq!(
        extract_project_id("https://show.bilibili.com/platform/detail.html?id=1002606&from=pc"),
        Ok(1002606)
    );
    assert!(extract_project_id("").is_err());
    assert!(extract_project_id("https://x/?a=1").is_err());
    let o = json!({"id": 1, "screen_id": 2, "price": 100, "display": "d"});
    let mut s = sel();
    s.buyer_indices = vec![];
    assert!(build_ticket_config(&ctx_with(o.clone()), &s, &[])
        .unwrap_err()
        .contains("实名"));
    let mut s = sel();
    s.ticket_index = 3;
    assert!(build_ticket_config(&ctx_with(o.clone()), &s, &[]).is_err());
    let mut s = sel();
    s.tel = " ".into();
    assert!(build_ticket_config(&ctx_with(o), &s, &[])
        .unwrap_err()
        .contains("电话"));
}

#[test]
fn purchase_context_e2e_via_mock() {
    let s = MockServer::start();
    s.mock("GET", "/api/ticket/project/getV2", vec![MockResponse::json(json!({"errno": 0, "data": {"id": 77, "name": "BW", "hotProject": true, "has_eticket": false,
        "sales_dates": [{"date": "2026-07-11"}], "screen_list": [{"id": 5, "name": "Day1", "express_fee": 1000, "ticket_list": [{"id": 9, "price": 10000, "desc": "VIP", "clickable": true, "sale_start": "2026-06-01 12:00:00"}]}]}}))]);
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
            json!({"errno": 0, "data": {"list": [{"name": "张三", "id_type": 0}]}}),
        )],
    );
    s.mock("GET", "/api/ticket/addr/list", vec![MockResponse::json(json!({"errno": 0, "data": {"addr_list": [{"id": 3, "name": "张三", "phone": "1", "prov": "上海", "city": "上海", "area": "浦东", "addr": "x路"}]}}))]);
    let c = BiliClient::new(Endpoints::all(s.url()));
    let ctx = fetch_purchase_context(
        &c,
        "https://show.bilibili.com/platform/detail.html?id=77",
        None,
        "alpha",
        "138",
    )
    .unwrap();
    assert_eq!(ctx.project_name, "BW");
    assert!(ctx.is_hot_project);
    assert_eq!(ctx.sales_dates, vec!["2026-07-11"]);
    let t = &ctx.ticket_options[0];
    assert_eq!(t["price"], 11000); // express fee added without e-ticket
    assert_eq!(
        t["display"],
        "Day1 - VIP - ￥110.0 - 可购买 - 【起售时间：2026-06-01 12:00:00】"
    );
    let cfg = build_ticket_config(&ctx, &sel(), &[]).unwrap();
    assert_eq!(cfg["deliver_info"]["addr"], "上海上海浦东x路");
    assert_eq!(
        cfg["detail"],
        "alpha-BW-Day1 - VIP - ￥110.0 - 可购买 - 【起售时间：2026-06-01 12:00:00】-张三"
    );
    assert_eq!(
        config_file_name(&cfg),
        "alpha-BW-Day1_-_VIP_-_￥110.0_-_可购买_-_【起售时间：2026-06-01_12_00_00】-张三.json"
    );
    s.mock(
        "GET",
        "/api/ticket/project/getV2",
        vec![MockResponse::json(
            json!({"errno": 100001, "msg": "项目不存在"}),
        )],
    );
}

// ---- port of tests/test_project_ticket_renovation.py ----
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
            "skuVenueInfo": {"venueName": "测试场馆", "addressDetail": "测试路 1 号"},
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

#[test]
fn test_ticket_renovation_link_extracts_project_id() {
    assert_eq!(
        extract_project_id(
            "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?bilibiliappTest=&id=1003217"
        ),
        Ok(1003217)
    );
}

#[test]
fn test_new_ticket_renovation_payload_normalizes_camel_case_ticket_fields() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(ticket_renovation_payload())],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let payload = fetch_project_payload_new(&c, 1003217).unwrap();
    let post = &s.requests_to("/mall-search-items/items_detail/info")[0];
    assert_eq!(post.header("origin"), Some("https://mall.bilibili.com"));
    assert_eq!(
        post.header("referer"),
        Some("https://mall.bilibili.com/neul-next/ticket-renovation/detail.html?bilibiliappTest=&id=1003217")
    );
    let sent: Value = serde_json::from_str(&post.body).unwrap();
    assert_eq!(sent, json!({"itemsId": 1003217, "itemsDetailPageType": 3}));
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

#[test]
fn test_new_ticket_renovation_ticket_list_produces_order_option() {
    let s = MockServer::start();
    s.mock(
        "POST",
        "/mall-search-items/items_detail/info",
        vec![MockResponse::json(ticket_renovation_payload())],
    );
    s.mock(
        "GET",
        "/api/ticket/linkgoods/list",
        vec![MockResponse::json(
            json!({"errno": 0, "data": {"list": []}}),
        )],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let payload = fetch_project_payload_new(&c, 1003217).unwrap();
    let options = fetch_ticket_options(&c, &payload, None).unwrap();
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
}
