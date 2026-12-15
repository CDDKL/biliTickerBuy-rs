//! Persisted runtime-settings helpers shared by routes and task services.
use crate::error::{bad, ApiError};
use crate::state::AppState;
use bili_core::engine::RuntimeSettings;
use bili_core::notify::NotifierConfig;
use serde_json::Value;

/// Reads a stored string setting, falling back to persisted defaults.
pub fn misc_string(s: &AppState, key: &str) -> String {
    bili_core::engine::setting_string(&|k| s.0.settings.get(k), key)
}

/// Reads a stored integer setting, falling back to persisted defaults.
pub fn misc_i64(s: &AppState, key: &str) -> i64 {
    bili_core::engine::setting_i64(&|k| s.0.settings.get(k), key)
}

/// Validates and normalizes one misc setting value before persistence.
pub fn validate_misc_setting(key: &str, value: &Value) -> Result<Value, ApiError> {
    bili_core::engine::validate_misc_setting(key, value).map_err(bad)
}

/// Builds the full persisted settings document (notify defaults + misc keys).
pub fn current_settings(s: &AppState) -> Value {
    bili_core::engine::settings_document(&|k| s.0.settings.get(k))
}

/// Loads the notifier settings from the persisted store.
pub fn notifier_config(s: &AppState) -> NotifierConfig {
    bili_core::engine::notifier_config_from(&|k| s.0.settings.get(k))
}

/// Loads the current runtime settings snapshot from the persisted store.
pub fn load_runtime_settings(s: &AppState) -> RuntimeSettings {
    RuntimeSettings::from_lookup(&|k| s.0.settings.get(k))
}
