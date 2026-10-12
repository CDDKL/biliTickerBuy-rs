//! Ticket task config (JSON produced by the legacy 配置 tab). Schema port in progress.
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TicketConfig {
    #[serde(rename = "projectId", alias = "project_id", default)]
    pub project_id: Option<Value>,
    #[serde(default)]
    pub screen_id: Option<Value>,
    #[serde(default)]
    pub sku_id: Option<Value>,
    #[serde(default)]
    pub count: Option<u32>,
    /// Unmodelled fields are preserved verbatim.
    #[serde(flatten)]
    pub extra: serde_json::Map<String, Value>,
}

impl TicketConfig {
    pub fn from_json(s: &str) -> bili_core::Result<Self> {
        Ok(serde_json::from_str(s)?)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_unknown_fields() {
        let c =
            super::TicketConfig::from_json(r#"{"project_id":1,"count":2,"buyer":"x"}"#).unwrap();
        assert_eq!(c.count, Some(2));
        assert!(c.extra.contains_key("buyer"));
    }
}
