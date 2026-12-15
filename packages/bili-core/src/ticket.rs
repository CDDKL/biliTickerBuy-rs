//! Project / ticket / buyer / address lookup and ticket-config generation
//! (port of `interface/project.py`, `interface/config.py`, `tab/go.py` preview).
//! New mall `items_detail/info` responses are normalized and fall back to the
//! legacy `project/getV2` API when the new endpoint fails.
use crate::auth::Cookie;
use crate::net::{errno, BiliClient};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

/// New mall project detail API endpoint (ticket renovation page).
pub const NEW_PROJECT_DETAIL_URL: &str =
    "https://mall.bilibili.com/mall-search-items/items_detail/info";
/// Public ticket renovation detail page URL.
pub const NEW_PROJECT_DETAIL_PAGE_URL: &str =
    "https://mall.bilibili.com/neul-next/ticket-renovation/detail.html";
/// Legacy show project detail API endpoint.
pub const OLD_PROJECT_DETAIL_URL: &str =
    "https://show.bilibili.com/api/ticket/project/getV2";

pub fn extract_project_id(input: &str) -> Result<i64, String> {
    let t = input.trim();
    if t.is_empty() {
        return Err("请输入活动链接或 ID".into());
    }
    if let Ok(n) = t.parse::<i64>() {
        return Ok(n);
    }
    let q = t
        .split_once('?')
        .map(|(_, q)| q.split('#').next().unwrap_or(""))
        .unwrap_or("");
    q.split('&')
        .filter_map(|kv| kv.split_once('='))
        .find(|(k, _)| *k == "id" || *k == "project_id")
        .and_then(|(_, v)| v.parse().ok())
        .ok_or_else(|| "无法从链接中解析活动 id".into())
}

pub fn sale_status(ticket: &Value) -> String {
    let m = match ticket.get("sale_flag_number").and_then(Value::as_i64) {
        Some(1) => "不可售",
        Some(2) => "预售",
        Some(3) => "停售",
        Some(4) => "售罄",
        Some(5) => "不可用",
        Some(6) => "库存紧张",
        Some(8) => "暂时售罄",
        Some(9) => "不在白名单",
        Some(101) => "未开始",
        Some(102) => "已结束",
        Some(103) => "未完成",
        Some(105) => "下架",
        Some(106) => "已取消",
        _ => "",
    };
    if !m.is_empty() {
        return m.into();
    }
    match ticket.get("clickable").and_then(Value::as_bool) {
        Some(true) => "可购买".into(),
        Some(false) => "不可购买".into(),
        None => "未知状态".into(),
    }
}

fn epoch_secs(v: Option<&Value>) -> i64 {
    let n = v
        .and_then(|v| v.as_i64().or_else(|| v.as_str()?.trim().parse().ok()))
        .unwrap_or(0);
    if n > 100_000_000_000 {
        n / 1000
    } else {
        n
    }
}

/// Unix seconds → `YYYY-MM-DD HH:MM:SS` in Beijing time.
pub fn beijing_datetime(ts: i64) -> String {
    let t = ts + 8 * 3600;
    let (days, sod) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}",
        sod / 3600,
        sod % 3600 / 60,
        sod % 60
    )
}

/// Link-goods `sale_start` is a Java Date string (`Sun Aug 30 17:00:00 CST 2026`, CST = China).
pub fn normalize_link_sale_start(ticket: &Value, screen: &Value) -> String {
    if let Some(s) = ticket.get("sale_start").and_then(Value::as_str) {
        if s.contains(" CST ") {
            let p: Vec<&str> = s.split_whitespace().collect();
            const MONTHS: [&str; 12] = [
                "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
            ];
            if p.len() >= 6 {
                if let (Some(mi), Ok(day), Ok(year)) = (
                    MONTHS.iter().position(|m| *m == p[1]),
                    p[2].parse::<u32>(),
                    p[5].parse::<i32>(),
                ) {
                    return format!("{year:04}-{:02}-{day:02} {}", mi + 1, p[3]);
                }
            }
        }
        if !s.is_empty() {
            return s.into();
        }
    }
    let ts = epoch_secs(screen.get("sale_start"));
    if ts > 0 {
        beijing_datetime(ts)
    } else {
        String::new()
    }
}

/// Returns the first key whose value is neither `null` nor an empty string.
fn first_value<'a>(payload: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    for key in keys {
        let Some(value) = payload.get(*key) else {
            continue;
        };
        let empty = match value {
            Value::Null => true,
            Value::String(s) => s.is_empty(),
            _ => false,
        };
        if !empty {
            return Some(value);
        }
    }
    None
}

/// Converts a JSON scalar to an integer the way Python's `int()` does,
/// returning `default` when conversion fails.
fn coerce_int(value: Option<&Value>, default: i64) -> i64 {
    let Some(value) = value else {
        return default;
    };
    match value {
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                i
            } else if let Some(f) = n.as_f64() {
                f as i64
            } else {
                default
            }
        }
        Value::String(s) => s.trim().parse::<i64>().or_else(|_| {
            s.trim()
                .parse::<f64>()
                .map(|f| f as i64)
                .map_err(|_| ())
        }).unwrap_or(default),
        Value::Bool(b) => {
            if *b {
                1
            } else {
                0
            }
        }
        _ => default,
    }
}

/// Checks whether a JSON value is Python-falsy (used for `bool(...)` fields).
fn is_truthy(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

/// Converts a JSON scalar to Python `str()` output.
fn py_string(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => "None".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(true)) => "True".to_string(),
        Some(Value::Bool(false)) => "False".to_string(),
        Some(other) => other.to_string(),
    }
}

/// Normalizes an epoch value to seconds (milliseconds are divided by 1000).
fn normalize_epoch_seconds(value: Option<&Value>) -> i64 {
    let timestamp = coerce_int(value, 0);
    if timestamp > 100_000_000_000 {
        timestamp / 1000
    } else {
        timestamp
    }
}

/// Normalizes a new-API ticket object, mirroring camelCase fields onto the
/// legacy snake_case keys used by the purchase flow.
pub fn normalize_new_ticket(
    ticket: &Value,
    project_id: i64,
    screen_id: &Value,
    screen_name: &Value,
) -> Value {
    let mut normalized = ticket.as_object().cloned().unwrap_or_default();
    let sale_flag = ticket
        .get("sale_flag")
        .filter(|v| !is_empty_value(v))
        .or_else(|| ticket.get("saleFlag").filter(|v| !is_empty_value(v)))
        .cloned();
    let mut sale_flag_number = ticket
        .get("sale_flag_number")
        .filter(|v| !is_empty_value(v))
        .or_else(|| ticket.get("saleFlagNumber").filter(|v| !is_empty_value(v)))
        .cloned();
    if let Some(Value::Object(flag_obj)) = sale_flag.as_ref() {
        let flag_value = Value::Object(flag_obj.clone());
        let nested = first_value(
            &flag_value,
            &["number", "sale_flag_number", "saleFlagNumber"],
        );
        if let Some(value) = nested {
            sale_flag_number = Some(value.clone());
        }
    }
    let fb = |keys: &[&str], default: Value| -> Value {
        first_value(ticket, keys)
            .cloned()
            .unwrap_or(default)
    };
    normalized.insert(
        "id".into(),
        fb(&["id", "sku_id", "skuId"], Value::Null),
    );
    normalized.insert(
        "desc".into(),
        fb(
            &[
                "desc",
                "ticket_desc",
                "ticketDesc",
                "sku_desc",
                "skuDesc",
                "sku_name",
                "skuName",
                "name",
            ],
            json!(""),
        ),
    );
    normalized.insert(
        "price".into(),
        json!(coerce_int(
            first_value(ticket, &["price", "ticket_price", "ticketPrice"]),
            0
        )),
    );
    normalized.insert(
        "sale_start".into(),
        fb(&["sale_start", "saleStart"], json!("")),
    );
    normalized.insert(
        "project_id".into(),
        json!(coerce_int(
            first_value(ticket, &["project_id", "projectId"]),
            project_id
        )),
    );
    normalized.insert(
        "screen_id".into(),
        fb(&["screen_id", "screenId"], screen_id.clone()),
    );
    normalized.insert(
        "screen_name".into(),
        fb(&["screen_name", "screenName"], screen_name.clone()),
    );
    if let Some(flag) = sale_flag {
        normalized.insert("sale_flag".into(), flag);
    }
    if let Some(number) = sale_flag_number {
        normalized.insert("sale_flag_number".into(), number);
    }
    if !normalized.contains_key("clickable") {
        if let Some(can_click) = ticket.get("canClick") {
            normalized.insert("clickable".into(), json!(is_truthy(Some(can_click))));
        }
    }
    Value::Object(normalized)
}

/// Returns whether a JSON value counts as empty for `_first_value` (`null` or
/// empty string).
fn is_empty_value(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(s) => s.is_empty(),
        _ => false,
    }
}

/// Normalizes a new-API screen object and its nested ticket list.
pub fn normalize_new_screen(screen: &Value, project_id: i64) -> Value {
    let mut normalized = screen.as_object().cloned().unwrap_or_default();
    let screen_id = first_value(screen, &["id", "screen_id", "screenId"])
        .cloned()
        .unwrap_or(Value::Null);
    let screen_name_value = first_value(
        screen,
        &[
            "name",
            "screen_name",
            "screenName",
            "start_time_str",
            "startTimeStr",
            "dateStr",
        ],
    );
    let screen_name = Value::String(
        screen_name_value
            .map(|v| py_string(Some(v)))
            .unwrap_or_default(),
    );
    let raw_tickets = first_value(screen, &["ticket_list", "ticketList"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    normalized.insert("id".into(), screen_id.clone());
    normalized.insert("name".into(), screen_name.clone());
    normalized.insert(
        "project_id".into(),
        json!(coerce_int(
            first_value(screen, &["project_id", "projectId"]),
            project_id
        )),
    );
    normalized.insert(
        "express_fee".into(),
        json!(coerce_int(
            first_value(screen, &["express_fee", "expressFee"]),
            0
        )),
    );
    normalized.insert(
        "start_time".into(),
        json!(normalize_epoch_seconds(first_value(
            screen,
            &["start_time", "startTime"]
        ))),
    );
    normalized.insert(
        "start_time_str".into(),
        first_value(screen, &["start_time_str", "startTimeStr", "dateStr"])
            .cloned()
            .unwrap_or(json!("")),
    );
    let tickets: Vec<Value> = raw_tickets
        .iter()
        .filter(|t| t.is_object())
        .map(|t| normalize_new_ticket(t, project_id, &screen_id, &screen_name))
        .collect();
    normalized.insert("ticket_list".into(), Value::Array(tickets));
    Value::Object(normalized)
}

/// Normalizes the `salesDates` array into objects carrying a `date` key.
pub fn normalize_sales_dates(raw_dates: Option<&Value>) -> Vec<Value> {
    let Some(Value::Array(items)) = raw_dates else {
        return Vec::new();
    };
    let mut dates = Vec::new();
    for item in items {
        if let Value::Object(obj) = item {
            let mut normalized = obj.clone();
            if let Some(date) = first_value(item, &["date", "dateStr"]) {
                normalized.insert("date".into(), Value::String(py_string(Some(date))));
            }
            dates.push(Value::Object(normalized));
        } else if !is_empty_value(item) {
            dates.push(json!({"date": py_string(Some(item))}));
        }
    }
    dates
}

/// Normalizes a new mall `items_detail` data object into the legacy project
/// payload shape used by the rest of the app.
pub fn normalize_new_project_payload(
    new_payload: &Value,
    project_id: i64,
) -> Result<Value, String> {
    let normalized_project_id = coerce_int(
        first_value(new_payload, &["projectId", "itemsId"]),
        project_id,
    );
    let raw_screens = first_value(new_payload, &["screenList", "screen_list"])
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if raw_screens.is_empty() {
        return Err("new project response missing screenList".into());
    }
    let screens: Vec<Value> = raw_screens
        .iter()
        .filter(|s| s.is_object())
        .map(|s| normalize_new_screen(s, normalized_project_id))
        .collect();
    let screen_start_times: Vec<i64> = screens
        .iter()
        .map(|s| normalize_epoch_seconds(s.get("start_time")))
        .filter(|t| *t > 0)
        .collect();
    let mut venue_info = match new_payload.get("skuVenueInfo") {
        Some(Value::Object(obj)) => obj.clone(),
        _ => Map::new(),
    };
    let venue_name = first_value(
        &Value::Object(venue_info.clone()),
        &["name", "venue_name", "venueName"],
    )
    .cloned()
    .unwrap_or(json!(""));
    venue_info.insert("name".into(), venue_name);
    let address_detail = first_value(
        &Value::Object(venue_info.clone()),
        &["address_detail", "addressDetail"],
    )
    .cloned()
    .unwrap_or(json!(""));
    venue_info.insert("address_detail".into(), address_detail);

    let end_time_raw = normalize_epoch_seconds(first_value(new_payload, &["endTime", "end_time"]));
    let end_time = if end_time_raw != 0 {
        end_time_raw
    } else {
        screen_start_times.iter().copied().max().unwrap_or(0)
    };
    let start_time = screen_start_times.iter().copied().min().unwrap_or(0);
    let has_eticket = !screens.iter().any(|screen| {
        coerce_int(screen.get("express_fee"), 0) > 0
    });
    Ok(json!({
        "id": normalized_project_id,
        "name": first_value(new_payload, &["projectName", "project_name"]).cloned().unwrap_or(json!("")),
        "hotProject": is_truthy(first_value(new_payload, &["hotProject", "hot_project"])),
        "has_eticket": has_eticket,
        "screen_list": screens,
        "sales_dates": normalize_sales_dates(first_value(new_payload, &["salesDates", "sales_dates"])),
        "venue_info": venue_info,
        "start_time": start_time,
        "end_time": end_time,
    }))
}

/// Fetches and normalizes project detail from the new mall `items_detail` API.
pub fn fetch_project_payload_new(c: &BiliClient, project_id: i64) -> Result<Value, String> {
    let mall = c.endpoints.mall.trim_end_matches('/');
    let referer = format!("{NEW_PROJECT_DETAIL_PAGE_URL}?bilibiliappTest=&id={project_id}");
    let url = format!("{mall}/mall-search-items/items_detail/info");
    let response = c
        .post_json_with(
            &url,
            &json!({"itemsId": project_id, "itemsDetailPageType": 3}),
            &[
                ("origin", "https://mall.bilibili.com"),
                ("referer", &referer),
            ],
        )
        .map_err(|e| e.to_string())?
        .json()
        .map_err(|e| e.to_string())?;
    let errno_value = if let Some(obj) = response.as_object() {
        if let Some(code) = obj.get("code") {
            Some(code.clone())
        } else {
            obj.get("errno").cloned()
        }
    } else {
        None
    };
    let errno_ok = match errno_value.as_ref() {
        None => true,
        Some(Value::Null) => true,
        Some(Value::Number(n)) => n.as_f64() == Some(0.0),
        Some(Value::Bool(b)) => !*b,
        _ => false,
    };
    if response.get("success") == Some(&Value::Bool(false)) || !errno_ok {
        let message = response
            .get("message")
            .or_else(|| response.get("msg"))
            .and_then(Value::as_str)
            .unwrap_or("failed to fetch new project");
        return Err(message.to_string());
    }
    let data = response
        .get("data")
        .filter(|v| v.is_object())
        .ok_or("new project response data is empty")?;
    normalize_new_project_payload(data, project_id)
}

/// Fetches project detail from the legacy `project/getV2` API.
pub fn fetch_project_payload_old(c: &BiliClient, project_id: i64) -> Result<Value, String> {
    let v = c
        .get_json(&format!(
            "{}/api/ticket/project/getV2?version=134&id={project_id}&project_id={project_id}",
            c.endpoints.show
        ))
        .map_err(|e| e.to_string())?;
    if errno(&v) != Some(0) {
        return Err(v["msg"]
            .as_str()
            .or(v["message"].as_str())
            .unwrap_or("failed to fetch project")
            .into());
    }
    match v.get("data") {
        Some(d @ Value::Object(_)) => Ok(d.clone()),
        _ => Err("old project response data is empty".into()),
    }
}

/// Fetches project detail, preferring the new mall API and falling back to the
/// legacy API when it fails.
pub fn fetch_project(c: &BiliClient, project_id: i64) -> Result<Value, String> {
    match fetch_project_payload_new(c, project_id) {
        Ok(payload) => Ok(payload),
        Err(new_error) => match fetch_project_payload_old(c, project_id) {
            Ok(payload) => Ok(payload),
            Err(old_error) => Err(format!(
                "failed to fetch project detail from new and old APIs: new={new_error}; old={old_error}"
            )),
        },
    }
}

/// Port of `_merge_link_goods`: append guest/merchandise screens; a broken entry never hides the others.
pub fn merge_link_goods(c: &BiliClient, screens: &[Value], project_id: i64) -> Vec<Value> {
    let mut merged = screens.to_vec();
    let show = &c.endpoints.show;
    let Ok(list) = c.get_json(&format!(
        "{show}/api/ticket/linkgoods/list?project_id={project_id}&page_type=0"
    )) else {
        return merged;
    };
    if errno(&list).unwrap_or(0) != 0 {
        return merged;
    }
    for good in list
        .pointer("/data/list")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
    {
        let Some(id) = good.get("id").filter(|v| !v.is_null() && *v != &json!(0)) else {
            continue;
        };
        let Ok(detail) = c.get_json(&format!("{show}/api/ticket/linkgoods/detail?link_id={id}"))
        else {
            continue;
        };
        if errno(&detail).unwrap_or(0) != 0 {
            continue;
        }
        let Some(item_id) = detail
            .pointer("/data/item_id")
            .filter(|v| !v.is_null())
            .cloned()
        else {
            continue;
        };
        for spec in detail
            .pointer("/data/specs_list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            let mut e = spec.clone();
            e["project_id"] = item_id.clone();
            e["link_id"] = id.clone();
            if let Some(list) = e.get_mut("ticket_list").and_then(Value::as_array_mut) {
                for t in list.iter_mut() {
                    let s = normalize_link_sale_start(t, &spec);
                    t["sale_start"] = json!(s);
                }
            }
            merged.push(e);
        }
    }
    merged
}

pub fn build_ticket_option(screen: &Value, ticket: &Value, hot: bool, has_eticket: bool) -> Value {
    let fee = if has_eticket {
        0
    } else {
        screen
            .get("express_fee")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0)
    };
    let price = ticket.get("price").and_then(Value::as_i64).unwrap_or(0) + fee;
    let mut o = ticket.clone();
    o["price"] = json!(price);
    o["screen"] = screen.get("name").cloned().unwrap_or(json!(""));
    o["screen_id"] = screen.get("id").cloned().unwrap_or(Value::Null);
    o["is_hot_project"] = json!(hot);
    o["project_id"] = screen.get("project_id").cloned().unwrap_or(Value::Null);
    o["sale_status"] = json!(sale_status(ticket));
    let price_value = price as f64 / 100.0;
    let price_text = if price_value.fract() == 0.0 {
        format!("{price_value:.1}")
    } else {
        format!("{price_value}")
    };
    o["display"] = json!(format!(
        "{} - {} - ￥{} - {} - 【起售时间：{}】",
        screen["name"].as_str().unwrap_or(""),
        ticket["desc"].as_str().unwrap_or(""),
        price_text,
        o["sale_status"].as_str().unwrap_or(""),
        ticket
            .get("sale_start")
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                o => o.to_string(),
            })
            .unwrap_or_default()
    ));
    if let Some(l) = screen
        .get("link_id")
        .filter(|v| !v.is_null() && *v != &json!(""))
    {
        o["link_id"] = l.clone();
    }
    o
}

pub fn fetch_ticket_options(
    c: &BiliClient,
    project: &Value,
    selected_date: Option<&str>,
) -> Result<Vec<Value>, String> {
    let hot = project
        .get("hotProject")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let et = project
        .get("has_eticket")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let pid = project
        .get("id")
        .and_then(Value::as_i64)
        .ok_or("project id missing")?;
    let date = selected_date.filter(|d| !d.is_empty() && *d != "全部日期");
    let screens = match date {
        Some(d) => c
            .get_json(&format!(
                "{}/api/ticket/project/infoByDate?id={pid}&date={d}",
                c.endpoints.show
            ))
            .map_err(|e| e.to_string())?
            .pointer("/data/screen_list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
        None => project
            .get("screen_list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default(),
    };
    let mut screens = merge_link_goods(c, &screens, pid);
    if let Some(d) = date {
        screens.retain(|s| {
            s.get("link_id").map_or(true, Value::is_null)
                || beijing_datetime(epoch_secs(s.get("start_time"))).starts_with(d)
        });
    }
    let mut out = vec![];
    for s in screens {
        if s.get("name").is_none() {
            continue;
        }
        let mut sc = s.clone();
        if sc.get("project_id").map_or(true, Value::is_null) {
            sc["project_id"] = json!(pid);
        }
        for t in s
            .get("ticket_list")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
        {
            out.push(build_ticket_option(&sc, &t, hot, et));
        }
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PurchaseContext {
    pub project_id: i64,
    pub project_name: String,
    pub project_url: String,
    pub username: String,
    pub phone: String,
    pub is_hot_project: bool,
    pub sales_dates: Vec<String>,
    pub selected_date: Option<String>,
    pub ticket_options: Vec<Value>,
    pub buyers: Vec<Value>,
    pub addresses: Vec<Value>,
}

pub fn fetch_purchase_context(
    c: &BiliClient,
    input: &str,
    selected_date: Option<&str>,
    username: &str,
    phone: &str,
) -> Result<PurchaseContext, String> {
    let pid = extract_project_id(input)?;
    let project = fetch_project(c, pid)?;
    let ticket_options = fetch_ticket_options(c, &project, selected_date)?;
    let show = &c.endpoints.show;
    let pid = project.get("id").and_then(Value::as_i64).unwrap_or(pid);
    let buyers = c
        .get_json(&format!(
            "{show}/api/ticket/buyer/list?is_default&projectId={pid}"
        ))
        .map_err(|e| e.to_string())?
        .pointer("/data/list")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let addresses = c
        .get_json(&format!("{show}/api/ticket/addr/list"))
        .map_err(|e| e.to_string())?
        .pointer("/data/addr_list")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(PurchaseContext {
        project_id: pid,
        project_name: project["name"].as_str().unwrap_or("").into(),
        project_url: format!("https://show.bilibili.com/platform/detail.html?id={pid}"),
        username: username.into(),
        phone: phone.into(),
        is_hot_project: project
            .get("hotProject")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        sales_dates: project
            .get("sales_dates")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|d| d["date"].as_str().map(String::from))
            .collect(),
        selected_date: selected_date.map(String::from),
        ticket_options,
        buyers,
        addresses,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Selection {
    pub ticket_index: usize,
    pub buyer_indices: Vec<usize>,
    pub address_index: usize,
    pub buyer: String,
    pub tel: String,
    #[serde(default)]
    pub phone: Option<String>,
}

/// Port of `build_ticket_config_from_selection` + `generate_ticket_config`.
pub fn build_ticket_config(
    ctx: &PurchaseContext,
    sel: &Selection,
    cookies: &[Cookie],
) -> Result<Value, String> {
    let ticket = ctx
        .ticket_options
        .get(sel.ticket_index)
        .ok_or("请选择有效的票档")?;
    if sel.buyer_indices.is_empty() {
        return Err("请至少选择一位实名购票人".into());
    }
    let buyers: Vec<Value> = sel
        .buyer_indices
        .iter()
        .map(|i| ctx.buyers.get(*i).cloned().ok_or("实名购票人选择无效"))
        .collect::<Result<_, _>>()?;
    let addr = ctx
        .addresses
        .get(sel.address_index)
        .ok_or("请选择有效的收货地址")?;
    if sel.buyer.trim().is_empty() {
        return Err("请填写联系人姓名".into());
    }
    if sel.tel.trim().is_empty() {
        return Err("请填写联系人电话".into());
    }
    let names: Vec<&str> = buyers
        .iter()
        .map(|b| b["name"].as_str().unwrap_or(""))
        .collect();
    let username = if ctx.username.is_empty() {
        "unknown-user"
    } else {
        &ctx.username
    };
    let detail = format!(
        "{username}-{}-{}-{}",
        ctx.project_name,
        ticket["display"].as_str().unwrap_or("unknown-ticket"),
        names.join("-")
    )
    .trim_matches('-')
    .to_string();
    let s = |k: &str| {
        addr.get(k)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let mut m = Map::new();
    m.insert("username".into(), json!(username));
    m.insert("detail".into(), json!(detail));
    m.insert("count".into(), json!(buyers.len()));
    m.insert("screen_id".into(), ticket["screen_id"].clone());
    m.insert(
        "project_id".into(),
        ticket
            .get("project_id")
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or(json!(ctx.project_id)),
    );
    m.insert(
        "is_hot_project".into(),
        ticket
            .get("is_hot_project")
            .cloned()
            .unwrap_or(json!(ctx.is_hot_project)),
    );
    m.insert("sku_id".into(), ticket["id"].clone());
    m.insert(
        "sale_start".into(),
        ticket.get("sale_start").cloned().unwrap_or(json!("")),
    );
    m.insert("order_type".into(), json!(1));
    m.insert(
        "pay_money".into(),
        json!(ticket["price"].as_i64().unwrap_or(0) * buyers.len() as i64),
    );
    m.insert("buyer_info".into(), json!(buyers));
    m.insert("buyer".into(), json!(sel.buyer.trim()));
    m.insert("tel".into(), json!(sel.tel.trim()));
    m.insert("deliver_info".into(), json!({"name": s("name"), "tel": s("phone"), "addr_id": addr.get("id").cloned().unwrap_or(json!(0)),
        "addr": format!("{}{}{}{}", s("prov"), s("city"), s("area"), s("addr"))}));
    m.insert("cookies".into(), json!(cookies));
    m.insert(
        "phone".into(),
        json!(sel.phone.clone().unwrap_or_else(|| ctx.phone.clone())),
    );
    if let Some(l) = ticket
        .get("link_id")
        .filter(|v| !v.is_null() && *v != &json!(""))
    {
        m.insert("link_id".into(), l.clone());
    }
    Ok(Value::Object(m))
}

/// Port of `tab/go.py::_render_ticket_preview` buyer line (plain text).
pub fn buyer_identity_line(config: &Value) -> String {
    let parts: Vec<String> = config["buyer_info"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|b| {
            let kind = match b["id_type"].as_i64() {
                Some(0) => "身份证",
                Some(1) => "护照",
                Some(2) => "港澳居民来往内地通行证",
                Some(3) => "台湾居民来往大陆通行证",
                _ => "证件",
            };
            format!("{}（{kind}）", b["name"].as_str().unwrap_or(""))
        })
        .collect();
    format!("实名：{}", parts.join("、"))
}

/// Safe file name for a generated config (port of `filename_filter`).
pub fn config_file_name(config: &Value) -> String {
    let raw = config["detail"].as_str().unwrap_or("config");
    let s: String = raw
        .chars()
        .map(|c| if "\\/:*?\"<>| ".contains(c) { '_' } else { c })
        .take(120)
        .collect();
    format!("{s}.json")
}
