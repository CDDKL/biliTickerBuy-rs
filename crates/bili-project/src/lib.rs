//! Project / ticket / buyer / address lookup and ticket-config generation
//! (port of `interface/project.py`, `interface/config.py`, `tab/go.py` preview).
//! Uses the `project/getV2` API; the newer mall `items_detail` normalisation is not ported.
use bili_auth::Cookie;
use bili_http::{errno, BiliClient};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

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

pub fn fetch_project(c: &BiliClient, project_id: i64) -> Result<Value, String> {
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
        _ => Err("project response data is empty".into()),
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
    o["display"] = json!(format!(
        "{} - {} - ￥{} - {} - 【起售时间：{}】",
        screen["name"].as_str().unwrap_or(""),
        ticket["desc"].as_str().unwrap_or(""),
        price as f64 / 100.0,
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
