//! Environment and test configuration for the local API server.
use bili_core::net::Endpoints;
use bili_core::notify::NotifyEndpoints;
use std::path::PathBuf;

/// Runtime configuration describing data storage, upstream endpoints, and update behavior.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Directory holding `cookies.json`, `config.json`, `tasks.json`, and `configs/`.
    pub data_dir: PathBuf,
    /// Optional Web UI static distribution directory.
    pub web_dist: Option<PathBuf>,
    /// Bilibili API endpoints; tests point these at a local mock server.
    pub endpoints: Endpoints,
    /// Notification endpoint overrides; tests point these at a local mock server.
    pub notify_endpoints: NotifyEndpoints,
    /// GitHub Releases API URL used to check for updates.
    pub releases_url: String,
    /// Installation directory used for self-update; `None` detects from the executable.
    pub update_install_dir: Option<PathBuf>,
    /// Whether the server restarts itself after replacing installation files.
    pub update_restart: bool,
    /// Empty = skip NTP (offline tests).
    pub ntp_servers: Vec<String>,
    /// Explicit Clash config path override; `None` uses env/platform discovery.
    pub clash_config_override: Option<PathBuf>,
    /// Explicit Mihomo binary override; `None` uses env/platform discovery.
    pub clash_binary_override: Option<PathBuf>,
}

impl ServerConfig {
    /// Builds an offline configuration where every upstream service points at `base`
    /// and Clash discovery is disabled.
    pub fn offline(base: &str, data_dir: PathBuf) -> Self {
        let missing_clash = data_dir.join("__offline_no_clash__.yaml");
        Self {
            data_dir,
            web_dist: None,
            endpoints: Endpoints::all(base),
            notify_endpoints: NotifyEndpoints::all(base),
            releases_url: format!("{}/repos/releases", base.trim_end_matches('/')),
            update_install_dir: None,
            update_restart: false,
            ntp_servers: vec![],
            clash_config_override: Some(missing_clash),
            clash_binary_override: None,
        }
    }

    /// Loads configuration from environment variables.
    /// Reads `BTB_DATA_DIR`, `BTB_WEB_DIST`, `BTB_{SHOW,PASSPORT,API,MALL}_BASE`,
    /// `BTB_NOTIFY_BASE`, `BTB_RELEASES_URL`, and `BTB_NTP_SERVERS` (comma list, `none` disables).
    pub fn from_env() -> Self {
        // Returns a trimmed non-empty environment variable value when present.
        let get = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        Self {
            data_dir: get("BTB_DATA_DIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(".")),
            web_dist: get("BTB_WEB_DIST").map(PathBuf::from),
            endpoints: Endpoints::from_env(),
            notify_endpoints: get("BTB_NOTIFY_BASE")
                .map(|b| NotifyEndpoints::all(&b))
                .unwrap_or_default(),
            releases_url: get("BTB_RELEASES_URL")
                .unwrap_or_else(|| bili_core::update::GITHUB_RELEASES_API.into()),
            update_install_dir: None,
            update_restart: true,
            ntp_servers: match get("BTB_NTP_SERVERS").as_deref() {
                Some("none") => vec![],
                Some(v) => v
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                None => bili_core::net::DEFAULT_NTP_SERVERS
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
            },
            clash_config_override: None,
            clash_binary_override: None,
        }
    }
}
