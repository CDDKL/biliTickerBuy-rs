//! Purchase flow (port target: `task/buy.py`, `task/buy_helpers.py`). Skeleton only.
use bili_core::ErrorCodes;

/// What the buy loop should do after an order-create response code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    Success,
    Retry,
    Reprepare,
    Stop,
}

pub fn classify(code: i64) -> Next {
    match code {
        0 => Next::Success,
        100051 | 100034 => Next::Reprepare,
        100003 | 100016 | 100039 | 100048 | 100017 => Next::Stop,
        _ => Next::Retry,
    }
}

pub fn describe(code: i64, ret: &serde_json::Value) -> String {
    ErrorCodes::format_attempt_result(code, ret)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn classification() {
        assert_eq!(classify(0), Next::Success);
        assert_eq!(classify(100009), Next::Retry);
        assert_eq!(classify(100051), Next::Reprepare);
        assert_eq!(classify(100048), Next::Stop);
    }
}
