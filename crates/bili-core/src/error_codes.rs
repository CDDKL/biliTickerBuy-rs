use serde_json::Value;

/// Known 会员购 order API error codes.
pub struct ErrorCodes;

const MESSAGES: &[(i64, &str)] = &[
    (0, "成功"),
    (3, "下单过于频繁，请稍后再试"),
    (100001, "暂无可售票或登录状态异常"),
    (100041, "未到开票时间"),
    (100044, "需要完成人机验证"),
    (100003, "重复购买"),
    (100016, "项目不可售"),
    (100039, "活动收摊啦,下次要快点哦"),
    (80110656, "活动收摊啦"),
    (100048, "已经下单，有尚未完成订单"),
    (100017, "票种不可售"),
    (100051, "订单准备过期，重新验证"),
    (100034, "票价错误"),
    (100009, "库存不足"),
    (219, "下单失败，请重试"),
    (221, "下单请求过多，请稍后再试"),
    (900001, "下单过快，被系统限制"),
    (900002, "当前请求较多，请稍后再试"),
];
const SHOW_RESPONSE_MSG: &[i64] = &[10003, 100003];

impl ErrorCodes {
    pub fn get_message(code: i64) -> Option<&'static str> {
        MESSAGES.iter().find(|(c, _)| *c == code).map(|(_, m)| *m)
    }
    pub fn get_message_or_unknown(code: i64) -> &'static str {
        Self::get_message(code).unwrap_or("未知错误码")
    }
    pub fn should_show_response_msg(code: i64) -> bool {
        SHOW_RESPONSE_MSG.contains(&code)
    }
    pub fn append_response_message(code: i64, base: &str, ret: Option<&Value>) -> String {
        let Some(ret) = ret.filter(|_| Self::should_show_response_msg(code)) else {
            return base.to_string();
        };
        let msg = ret
            .get("msg")
            .or_else(|| ret.get("message"))
            .map(|v| match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                o => o.to_string(),
            })
            .unwrap_or_default();
        let msg = msg.trim();
        if msg.is_empty() {
            base.to_string()
        } else {
            format!("{base} | msg: {msg}")
        }
    }
    pub fn format_attempt_result(err: i64, ret: &Value) -> String {
        let base = match Self::get_message(err) {
            Some(r) => format!("[{err}] {r}"),
            None => format!("[{err}] 未知错误码 | {ret}"),
        };
        Self::append_response_message(err, &base, Some(ret))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn known_and_unknown() {
        assert_eq!(ErrorCodes::get_message(100009), Some("库存不足"));
        assert_eq!(ErrorCodes::get_message_or_unknown(42), "未知错误码");
    }
    #[test]
    fn appends_msg_only_for_whitelisted() {
        let r = json!({"msg": " 已购买 "});
        assert_eq!(
            ErrorCodes::format_attempt_result(100003, &r),
            "[100003] 重复购买 | msg: 已购买"
        );
        assert_eq!(
            ErrorCodes::format_attempt_result(100009, &r),
            "[100009] 库存不足"
        );
        assert!(ErrorCodes::format_attempt_result(7, &json!({})).starts_with("[7] 未知错误码 | "));
    }
}
