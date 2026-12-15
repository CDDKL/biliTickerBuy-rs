//! Persisted ticket-config file helpers under `<data_dir>/configs/`.
use crate::error::{bad, ApiError};
use crate::state::AppState;
use axum::http::StatusCode;
use serde_json::Value;
use std::path::Path as StdPath;

/// Rejects filenames containing path separators, leading dots, or non-JSON suffixes.
pub fn safe_name(name: &str) -> Result<String, ApiError> {
    if name.contains('/')
        || name.contains('\\')
        || name.starts_with('.')
        || !name.ends_with(".json")
    {
        return Err(bad("非法文件名"));
    }
    Ok(name.into())
}

/// Loads and parses a saved config by filename, returning 404 when missing.
pub fn load_config(s: &AppState, name: &str) -> Result<Value, ApiError> {
    let p = s.0.cfg.data_dir.join("configs").join(safe_name(name)?);
    let t = std::fs::read_to_string(p)
        .map_err(|_| ApiError(StatusCode::NOT_FOUND, format!("配置不存在：{name}")))?;
    serde_json::from_str(&t).map_err(bad)
}

/// Returns an available config filename, suffixing `_2`, `_3` on collisions.
pub fn unique_config_file_name(dir: &StdPath, base: &str) -> String {
    if !dir.join(base).exists() {
        return base.to_string();
    }
    let stem = base.strip_suffix(".json").unwrap_or(base);
    for i in 2u64.. {
        let candidate = format!("{stem}_{i}.json");
        if !dir.join(&candidate).exists() {
            return candidate;
        }
    }
    unreachable!()
}

/// Writes a newly generated config under a unique filename and returns that filename.
pub fn write_new_config(s: &AppState, cfg: &Value) -> std::io::Result<String> {
    let dir = s.0.cfg.data_dir.join("configs");
    std::fs::create_dir_all(&dir)?;
    let name = unique_config_file_name(&dir, &bili_core::ticket::config_file_name(cfg));
    std::fs::write(dir.join(&name), serde_json::to_string_pretty(cfg).unwrap())?;
    Ok(name)
}
