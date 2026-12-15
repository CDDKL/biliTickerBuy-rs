//! Payment result helpers (port of `build_payment_result*`).
use crate::net::{errno, BiliClient};
use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PaymentResult {
    pub order_id: Value,
    pub order_detail_url: String,
    pub payment_code_url: Option<String>,
    pub payment_qr_url: String,
}

pub fn order_detail_url(show_base: &str, order_id: &Value) -> String {
    format!(
        "{show_base}/platform/orderDetail.html?order_id={}",
        crate::engine::helpers::value_to_plain(order_id)
    )
}

pub fn build_order_detail_payment_result(show_base: &str, order_id: &Value) -> PaymentResult {
    let u = order_detail_url(show_base, order_id);
    PaymentResult {
        order_id: order_id.clone(),
        order_detail_url: u.clone(),
        payment_code_url: None,
        payment_qr_url: u,
    }
}

pub fn get_qrcode_url(c: &BiliClient, order_id: &Value) -> Result<String, String> {
    let url = format!(
        "{}/api/ticket/order/getPayParam?order_id={}",
        c.endpoints.show,
        crate::engine::helpers::value_to_plain(order_id)
    );
    let v = c.get_json(&url).map_err(|e| e.to_string())?;
    if errno(&v) == Some(0) {
        if let Some(s) = v.pointer("/data/code_url").and_then(Value::as_str) {
            return Ok(s.into());
        }
    }
    Err("获取二维码失败".into())
}

pub fn build_payment_result(c: &BiliClient, order_id: &Value) -> Result<PaymentResult, String> {
    let mut r = build_order_detail_payment_result(&c.endpoints.show, order_id);
    r.payment_code_url = Some(get_qrcode_url(c, order_id)?);
    Ok(r)
}

pub fn build_payment_result_with_fallback(
    c: &BiliClient,
    order_id: &Value,
) -> (PaymentResult, Option<String>) {
    match build_payment_result(c, order_id) {
        Ok(r) => (r, None),
        Err(e) => (
            build_order_detail_payment_result(&c.endpoints.show, order_id),
            Some(e),
        ),
    }
}
