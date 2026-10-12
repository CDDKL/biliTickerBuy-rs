//! `cookies.json` / `config.json` key-value store, TinyDB-compatible
//! (`{"_default": {"1": {"key": k, "value": v}}}`). Port of `util/Storage/KVDatabase.py`.
use serde_json::{json, Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct KvStore {
    path: Option<PathBuf>,
    docs: Mutex<Map<String, Value>>,
}

impl KvStore {
    pub fn memory() -> Self {
        Self {
            path: None,
            docs: Mutex::default(),
        }
    }

    /// Open (and repair, like `_ensure_valid_tinydb_file`) a TinyDB JSON file.
    pub fn open(path: impl AsRef<Path>) -> std::io::Result<Self> {
        let path = path.as_ref().to_path_buf();
        let docs = if path.is_file() {
            let raw = std::fs::read_to_string(&path)?;
            let (docs, repaired) = normalize(serde_json::from_str::<Value>(&raw).ok());
            if repaired {
                let _ = std::fs::copy(
                    &path,
                    path.with_extension(format!(
                        "{}.bak",
                        path.extension().and_then(|e| e.to_str()).unwrap_or("")
                    )),
                );
            }
            docs
        } else {
            Map::new()
        };
        let s = Self {
            path: Some(path),
            docs: Mutex::new(docs),
        };
        s.flush()?;
        Ok(s)
    }

    fn flush(&self) -> std::io::Result<()> {
        let Some(p) = &self.path else { return Ok(()) };
        if let Some(d) = p.parent() {
            if !d.as_os_str().is_empty() {
                std::fs::create_dir_all(d)?;
            }
        }
        let body = json!({"_default": Value::Object(self.docs.lock().unwrap().clone())});
        std::fs::write(p, serde_json::to_string_pretty(&body).unwrap())
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.docs
            .lock()
            .unwrap()
            .values()
            .find(|d| d["key"] == key)
            .map(|d| d["value"].clone())
    }
    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// Upsert.
    pub fn insert(&self, key: &str, value: Value) -> std::io::Result<()> {
        {
            let mut docs = self.docs.lock().unwrap();
            if let Some(d) = docs.values_mut().find(|d| d["key"] == key) {
                d["value"] = value;
            } else {
                let next = docs
                    .keys()
                    .filter_map(|k| k.parse::<u64>().ok())
                    .max()
                    .unwrap_or(0)
                    + 1;
                docs.insert(next.to_string(), json!({"key": key, "value": value}));
            }
        }
        self.flush()
    }

    pub fn remove(&self, key: &str) -> std::io::Result<()> {
        self.docs.lock().unwrap().retain(|_, d| d["key"] != key);
        self.flush()
    }

    pub fn get_as_int(&self, key: &str, default: i64) -> i64 {
        match self.get(key) {
            Some(Value::Number(n)) => n.as_i64().unwrap_or(default),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(default),
            _ => default,
        }
    }
    pub fn get_as_bool(&self, key: &str, default: bool) -> bool {
        match self.get(key) {
            Some(Value::Bool(b)) => b,
            Some(Value::String(s)) => match s.trim().to_lowercase().as_str() {
                "1" | "true" | "yes" | "y" | "on" => true,
                "0" | "false" | "no" | "n" | "off" | "" => false,
                _ => default,
            },
            Some(Value::Number(n)) => n.as_i64().map(|v| v != 0).unwrap_or(default),
            _ => default,
        }
    }
}

/// Returns (docs, needs_backup).
fn normalize(v: Option<Value>) -> (Map<String, Value>, bool) {
    match v {
        Some(Value::Object(o)) => {
            if let Some(Value::Object(d)) = o.get("_default") {
                if d.keys()
                    .all(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_digit()))
                {
                    return (d.clone(), false);
                }
            }
            if o.is_empty() {
                return (Map::new(), false);
            }
            // flat legacy dict → migrate
            let docs = o
                .into_iter()
                .enumerate()
                .map(|(i, (k, v))| ((i + 1).to_string(), json!({"key": k, "value": v})))
                .collect();
            (docs, true)
        }
        _ => (Map::new(), true),
    }
}
