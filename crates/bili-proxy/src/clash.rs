//! Built-in Clash/Mihomo discovery and isolated per-node HTTP listener runtime.
//!
//! Reads the locally active Clash profile (inline `proxies`), launches a detached
//! auxiliary Mihomo core with one loopback HTTP listener per node, and health
//! checks listeners against Bilibili before exposing them as task proxy URLs.

use serde_yaml_ng::{Mapping, Value as YamlValue};
use std::collections::HashSet;
use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

const CLASH_CONFIG_ENV: &str = "BTB_CLASH_CONFIG";
const CLASH_BIN_ENV: &str = "BTB_CLASH_BIN";
const MAX_CLASH_NODES: usize = 64;
/// Default maximum number of Clash node listeners used at once; kept small to
/// avoid triggering upstream node-provider rate limits.
pub const DEFAULT_MAX_CLASH_PROXY_PORTS: usize = 3;
const PROBE_URL: &str = "https://api.bilibili.com/x/web-interface/zone";
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const HEALTH_TTL: Duration = Duration::from_secs(600);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(6);
const BROWSER_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/126.0.0.0 Safari/537.36 Edg/126.0.0.0";

/// User-facing failures from Clash config discovery or auxiliary runtime startup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClashError {
    ConfigNotFound,
    BinaryNotFound,
    InvalidConfig(String),
    NoProxies,
    SpawnFailed(String),
    NoHealthyNodes,
}

impl fmt::Display for ClashError {
    /// Formats the error as a concise Chinese message for the Web UI.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfigNotFound => write!(
                f,
                "未检测到 Clash/Mihomo 配置，请先运行 Clash Verge 或设置 {CLASH_CONFIG_ENV}"
            ),
            Self::BinaryNotFound => write!(
                f,
                "未找到 Mihomo/Clash 内核，请安装 Clash Verge 或设置 {CLASH_BIN_ENV}"
            ),
            Self::InvalidConfig(message) => write!(f, "Clash 配置解析失败：{message}"),
            Self::NoProxies => write!(f, "Clash 配置中没有可用的节点"),
            Self::SpawnFailed(message) => write!(f, "启动 Clash 辅助内核失败：{message}"),
            Self::NoHealthyNodes => {
                write!(f, "Clash 节点均不可用（无法连接 B 站），请检查节点或订阅")
            }
        }
    }
}

impl std::error::Error for ClashError {}

/// Parsed active Clash profile containing deduplicated inline node definitions.
#[derive(Debug)]
struct ParsedProfile {
    proxies: Vec<YamlValue>,
    interface_name: Option<String>,
}

/// Maps one local loopback listener port to its Clash proxy node name.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ListenerBinding {
    node_name: String,
    port: u16,
}

/// Healthy listener metadata kept for cache reuse and unique exit-IP selection.
#[derive(Debug, Clone)]
struct HealthyProxy {
    url: String,
    #[allow(dead_code)]
    node_name: String,
    #[allow(dead_code)]
    exit_ip: String,
}

/// Live auxiliary Mihomo process and its listener/health cache state.
struct ActiveRuntime {
    fingerprint: String,
    bindings: Vec<ListenerBinding>,
    healthy: Vec<HealthyProxy>,
    healthy_at: Option<Instant>,
}

/// Mutable manager state guarded by a mutex; `child` is the running helper core.
#[derive(Default)]
struct RuntimeState {
    child: Option<Child>,
    active: Option<ActiveRuntime>,
}

/// Manages discovery, spawning and health checking of Clash node listeners.
pub struct ClashManager {
    state_dir: PathBuf,
    config_override: Option<PathBuf>,
    binary_override: Option<PathBuf>,
    inner: Mutex<RuntimeState>,
}

impl ClashManager {
    /// Creates a manager that stores helper files under `state_dir` and uses
    /// automatic config/core discovery.
    pub fn new(state_dir: PathBuf) -> Self {
        Self {
            state_dir,
            config_override: None,
            binary_override: None,
            inner: Mutex::new(RuntimeState::default()),
        }
    }

    /// Creates a manager with explicit config/core overrides, used by tests.
    pub fn with_executables(
        state_dir: PathBuf,
        config_path: Option<PathBuf>,
        binary_path: Option<PathBuf>,
    ) -> Self {
        Self {
            state_dir,
            config_override: config_path,
            binary_override: binary_path,
            inner: Mutex::new(RuntimeState::default()),
        }
    }

    /// Returns loopback HTTP proxy URLs for healthy Clash nodes with unique
    /// exit IPs, launching or refreshing the auxiliary Mihomo core as needed.
    /// Exposes/uses every parsed node up to the built-in discovery cap.
    pub fn proxy_pool(&self) -> Result<Vec<String>, ClashError> {
        self.proxy_pool_with_limit(MAX_CLASH_NODES)
    }

    /// Returns loopback HTTP proxy URLs for up to `max_nodes` healthy Clash
    /// nodes with unique exit IPs. The auxiliary core is configured with at
    /// most that many listeners; changing the limit restarts the core.
    pub fn proxy_pool_with_limit(&self, max_nodes: usize) -> Result<Vec<String>, ClashError> {
        let limit = max_nodes.clamp(1, MAX_CLASH_NODES);
        let config_path = discover_config_path(self.config_override.as_deref())
            .ok_or(ClashError::ConfigNotFound)?;
        let raw = std::fs::read_to_string(&config_path).map_err(|e| {
            ClashError::InvalidConfig(format!("无法读取 {}：{e}", config_path.display()))
        })?;
        let fingerprint = format!("{}:limit={limit}", file_fingerprint(&config_path, &raw));
        let mut state = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        let reuse = state
            .active
            .as_ref()
            .is_some_and(|active| active.fingerprint == fingerprint)
            && ensure_child_running(&mut state.child);
        let mut active = if reuse {
            state.active.take().expect("active runtime checked above")
        } else {
            stop_child(&mut state.child);
            state.active = None;
            let binary = discover_binary_path(self.binary_override.as_deref())
                .ok_or(ClashError::BinaryNotFound)?;
            self.start_runtime(&binary, &raw, &fingerprint, limit, &mut state.child)?
        };

        if active
            .healthy_at
            .is_some_and(|at| at.elapsed() < HEALTH_TTL)
            && !active.healthy.is_empty()
        {
            let urls = active.healthy.iter().map(|item| item.url.clone()).collect();
            state.active = Some(active);
            return Ok(urls);
        }

        let healthy = probe_nodes(&active.bindings);
        if healthy.is_empty() {
            state.active = Some(active);
            return Err(ClashError::NoHealthyNodes);
        }
        active.healthy = healthy;
        active.healthy_at = Some(Instant::now());
        let urls = active.healthy.iter().map(|item| item.url.clone()).collect();
        state.active = Some(active);
        Ok(urls)
    }

    /// Parses the profile, generates an isolated Mihomo config, spawns the
    /// helper core, and waits until every listener accepts connections.
    fn start_runtime(
        &self,
        binary: &Path,
        raw: &str,
        fingerprint: &str,
        max_nodes: usize,
        child_slot: &mut Option<Child>,
    ) -> Result<ActiveRuntime, ClashError> {
        let profile = parse_clash_profile_limited(raw, max_nodes)?;
        let bindings = build_bindings(&profile.proxies)?;
        let config_yaml = build_aux_config(
            &profile.proxies,
            &bindings,
            profile.interface_name.as_deref(),
        )?;
        std::fs::create_dir_all(&self.state_dir)
            .map_err(|e| ClashError::SpawnFailed(format!("无法创建辅助内核目录：{e}")))?;
        let config_path = self.state_dir.join("config.yaml");
        std::fs::write(&config_path, config_yaml)
            .map_err(|e| ClashError::SpawnFailed(format!("无法写入辅助内核配置：{e}")))?;
        restrict_file_permissions(&config_path);
        let log_path = self.state_dir.join("mihomo.log");
        let log = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log_path)
            .map_err(|e| ClashError::SpawnFailed(format!("无法打开辅助内核日志：{e}")))?;
        let log_err = log
            .try_clone()
            .map_err(|e| ClashError::SpawnFailed(format!("无法复制日志句柄：{e}")))?;

        let mut command = Command::new(binary);
        command
            .arg("-d")
            .arg(&self.state_dir)
            .arg("-f")
            .arg(&config_path)
            .stdin(Stdio::null())
            .stdout(Stdio::from(log))
            .stderr(Stdio::from(log_err));
        hide_console_window(&mut command);
        let mut child = command
            .spawn()
            .map_err(|e| ClashError::SpawnFailed(format!("{}：{e}", binary.display())))?;
        if let Err(error) = wait_for_listeners(&mut child, &bindings, &log_path) {
            stop_child(&mut Some(child));
            return Err(error);
        }
        *child_slot = Some(child);
        Ok(ActiveRuntime {
            fingerprint: fingerprint.to_string(),
            bindings,
            healthy: Vec::new(),
            healthy_at: None,
        })
    }
}

impl Drop for ClashManager {
    /// Terminates the auxiliary Mihomo child process when the server shuts down.
    fn drop(&mut self) {
        let mut state = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        stop_child(&mut state.child);
    }
}

/// Builds a stable fingerprint from config metadata and content length.
fn file_fingerprint(path: &Path, raw: &str) -> String {
    let modified = std::fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{modified}:{}", raw.len())
}

/// Returns the first existing Clash config path from overrides, env or known locations.
fn discover_config_path(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return path.is_file().then(|| path.to_path_buf());
    }
    if let Some(path) = non_empty_env_path(CLASH_CONFIG_ENV) {
        return path.is_file().then_some(path);
    }
    config_candidates().into_iter().find(|path| path.is_file())
}

/// Reads a non-empty path from an environment variable.
fn non_empty_env_path(key: &str) -> Option<PathBuf> {
    let value = std::env::var(key).ok()?;
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// Returns candidate Clash/Mihomo config paths for the current platform.
fn config_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(home) = home_dir() {
        let app_dirs = [
            home.join("Library/Application Support/io.github.clash-verge-rev.clash-verge-rev"),
            home.join("Library/Application Support/clash-verge"),
            home.join("Library/Application Support/Clash Verge"),
            home.join(".local/share/io.github.clash-verge-rev.clash-verge-rev"),
            home.join(".local/share/clash-verge"),
            home.join(".config/clash-verge-rev"),
            home.join(".config/clash-verge"),
        ];
        for dir in app_dirs {
            candidates.push(dir.join("clash-verge.yaml"));
            candidates.push(dir.join("config.yaml"));
        }
        candidates.push(home.join(".config/clash/config.yaml"));
        candidates.push(home.join(".config/mihomo/config.yaml"));
    }
    for key in ["APPDATA", "LOCALAPPDATA"] {
        if let Some(dir) = non_empty_env_path(key) {
            for sub in [
                "io.github.clash-verge-rev.clash-verge-rev",
                "clash-verge",
                "Clash Verge",
            ] {
                candidates.push(dir.join(sub).join("clash-verge.yaml"));
                candidates.push(dir.join(sub).join("config.yaml"));
            }
        }
    }
    candidates
}

/// Returns the user's home directory from platform environment variables.
fn home_dir() -> Option<PathBuf> {
    non_empty_env_path("HOME").or_else(|| non_empty_env_path("USERPROFILE"))
}

/// Returns the first existing Mihomo/Clash executable from overrides, env, PATH or app bundles.
fn discover_binary_path(override_path: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = override_path {
        return path.is_file().then(|| path.to_path_buf());
    }
    if let Some(path) = non_empty_env_path(CLASH_BIN_ENV) {
        return path.is_file().then_some(path);
    }
    let names: &[&str] = if cfg!(windows) {
        &[
            "mihomo.exe",
            "verge-mihomo.exe",
            "clash-meta.exe",
            "clash.exe",
        ]
    } else {
        &["mihomo", "verge-mihomo", "clash-meta", "clash"]
    };
    if let Some(path) = find_in_path(names) {
        return Some(path);
    }
    binary_candidates().into_iter().find(|path| path.is_file())
}

/// Finds the first executable with one of `names` in the PATH directories.
fn find_in_path(names: &[&str]) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        for name in names {
            let candidate = dir.join(name);
            if is_executable_file(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

/// Returns whether a path is a file (and executable on Unix).
fn is_executable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .map(|meta| meta.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        true
    }
}

/// Returns known application-bundle / package-install Mihomo binary paths.
fn binary_candidates() -> Vec<PathBuf> {
    let mut candidates = vec![
        PathBuf::from("/Applications/Clash Verge.app/Contents/MacOS/verge-mihomo"),
        PathBuf::from("/Applications/Clash Verge Rev.app/Contents/MacOS/verge-mihomo"),
        PathBuf::from("/usr/bin/mihomo"),
        PathBuf::from("/usr/local/bin/mihomo"),
        PathBuf::from("/opt/clash-verge/verge-mihomo"),
    ];
    if let Some(home) = home_dir() {
        candidates.push(home.join("Applications/Clash Verge.app/Contents/MacOS/verge-mihomo"));
    }
    for key in ["PROGRAMFILES", "LOCALAPPDATA"] {
        if let Some(base) = non_empty_env_path(key) {
            candidates.push(base.join("Clash Verge").join("verge-mihomo.exe"));
            candidates.push(
                base.join("Programs")
                    .join("Clash Verge")
                    .join("verge-mihomo.exe"),
            );
        }
    }
    candidates
}

/// Parses a Clash YAML profile into deduplicated inline proxy definitions,
/// capped at the built-in maximum node count (used by unit tests).
#[cfg(test)]
fn parse_clash_profile(raw: &str) -> Result<ParsedProfile, ClashError> {
    parse_clash_profile_limited(raw, MAX_CLASH_NODES)
}

/// Parses a Clash YAML profile keeping at most `max_nodes` deduplicated inline
/// proxy definitions in profile order.
fn parse_clash_profile_limited(raw: &str, max_nodes: usize) -> Result<ParsedProfile, ClashError> {
    let limit = max_nodes.clamp(1, MAX_CLASH_NODES);
    let document: YamlValue =
        serde_yaml_ng::from_str(raw).map_err(|e| ClashError::InvalidConfig(e.to_string()))?;
    let mapping = document
        .as_mapping()
        .ok_or_else(|| ClashError::InvalidConfig("配置根节点不是对象".to_string()))?;
    let proxies = mapping_get(mapping, "proxies")
        .and_then(YamlValue::as_sequence)
        .ok_or(ClashError::NoProxies)?;
    let mut seen = HashSet::new();
    let mut unique = Vec::new();
    for proxy in proxies {
        let Some(map) = proxy.as_mapping() else {
            continue;
        };
        let Some(name) = mapping_get(map, "name").and_then(YamlValue::as_str) else {
            continue;
        };
        if name.trim().is_empty() {
            continue;
        }
        let mut attributes = map.clone();
        attributes.remove(yaml_key("name"));
        let key = serde_yaml_ng::to_string(&attributes).unwrap_or_default();
        if key.is_empty() || !seen.insert(key) {
            continue;
        }
        unique.push(proxy.clone());
        if unique.len() >= limit {
            break;
        }
    }
    if unique.is_empty() {
        return Err(ClashError::NoProxies);
    }
    let interface_name = mapping_get(mapping, "interface-name")
        .and_then(YamlValue::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    Ok(ParsedProfile {
        proxies: unique,
        interface_name,
    })
}

/// Looks up a string key in a YAML mapping.
fn mapping_get<'a>(mapping: &'a Mapping, key: &str) -> Option<&'a YamlValue> {
    mapping.get(YamlValue::String(key.to_string()))
}

/// Builds a YAML string key value.
fn yaml_key(key: &str) -> YamlValue {
    YamlValue::String(key.to_string())
}

/// Allocates one loopback HTTP listener port per proxy and pairs it with the node name.
fn build_bindings(proxies: &[YamlValue]) -> Result<Vec<ListenerBinding>, ClashError> {
    let ports = allocate_local_ports(proxies.len())?;
    let mut bindings = Vec::with_capacity(proxies.len());
    for (proxy, port) in proxies.iter().zip(ports) {
        let name = proxy
            .as_mapping()
            .and_then(|map| mapping_get(map, "name"))
            .and_then(YamlValue::as_str)
            .ok_or(ClashError::NoProxies)?;
        bindings.push(ListenerBinding {
            node_name: name.to_string(),
            port,
        });
    }
    Ok(bindings)
}

/// Reserves and releases `count` distinct ephemeral loopback TCP ports.
fn allocate_local_ports(count: usize) -> Result<Vec<u16>, ClashError> {
    let mut listeners = Vec::with_capacity(count);
    for _ in 0..count {
        let listener = TcpListener::bind(("127.0.0.1", 0))
            .map_err(|e| ClashError::SpawnFailed(format!("无法分配本地监听端口：{e}")))?;
        listeners.push(listener);
    }
    let mut ports = Vec::with_capacity(count);
    for listener in listeners {
        let port = listener
            .local_addr()
            .map_err(|e| ClashError::SpawnFailed(format!("无法读取监听端口：{e}")))?
            .port();
        ports.push(port);
    }
    Ok(ports)
}

/// Generates the isolated Mihomo config exposing one HTTP listener per node.
fn build_aux_config(
    proxies: &[YamlValue],
    bindings: &[ListenerBinding],
    interface_name: Option<&str>,
) -> Result<String, ClashError> {
    let listeners = bindings
        .iter()
        .enumerate()
        .map(|(index, binding)| {
            let mut item = Mapping::new();
            item.insert(
                yaml_key("name"),
                YamlValue::String(format!("btb-{:02}", index + 1)),
            );
            item.insert(yaml_key("type"), YamlValue::String("http".to_string()));
            item.insert(
                yaml_key("port"),
                YamlValue::Number((binding.port as u64).into()),
            );
            item.insert(
                yaml_key("listen"),
                YamlValue::String("127.0.0.1".to_string()),
            );
            item.insert(
                yaml_key("proxy"),
                YamlValue::String(binding.node_name.clone()),
            );
            YamlValue::Mapping(item)
        })
        .collect();
    let mut config = Mapping::new();
    for key in [
        "port",
        "socks-port",
        "mixed-port",
        "redir-port",
        "tproxy-port",
    ] {
        config.insert(yaml_key(key), YamlValue::Number(0u64.into()));
    }
    config.insert(yaml_key("allow-lan"), YamlValue::Bool(false));
    config.insert(
        yaml_key("bind-address"),
        YamlValue::String("127.0.0.1".to_string()),
    );
    config.insert(yaml_key("mode"), YamlValue::String("rule".to_string()));
    config.insert(
        yaml_key("log-level"),
        YamlValue::String("warning".to_string()),
    );
    config.insert(yaml_key("ipv6"), YamlValue::Bool(false));
    if let Some(interface_name) = interface_name {
        config.insert(
            yaml_key("interface-name"),
            YamlValue::String(interface_name.to_string()),
        );
    }
    config.insert(yaml_key("proxies"), YamlValue::Sequence(proxies.to_vec()));
    config.insert(yaml_key("listeners"), YamlValue::Sequence(listeners));
    config.insert(
        yaml_key("rules"),
        YamlValue::Sequence(vec![YamlValue::String("MATCH,DIRECT".to_string())]),
    );
    serde_yaml_ng::to_string(&YamlValue::Mapping(config))
        .map_err(|e| ClashError::InvalidConfig(e.to_string()))
}

/// Restricts a generated config file to the current user on Unix systems.
fn restrict_file_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

/// Hides the spawned console window on Windows builds.
fn hide_console_window(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    #[cfg(not(windows))]
    {
        let _ = command;
    }
}

/// Waits until all generated listener ports accept TCP connections or the
/// helper process fails to start.
fn wait_for_listeners(
    child: &mut Child,
    bindings: &[ListenerBinding],
    log_path: &Path,
) -> Result<(), ClashError> {
    let deadline = Instant::now() + STARTUP_TIMEOUT;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            let tail = read_log_tail(log_path);
            let detail = if tail.is_empty() {
                status.to_string()
            } else {
                format!("{status}：{tail}")
            };
            return Err(ClashError::SpawnFailed(format!(
                "Clash 辅助内核提前退出（{detail}）"
            )));
        }
        let ready = bindings.iter().all(|binding| {
            let addr = SocketAddr::from(([127, 0, 0, 1], binding.port));
            TcpStream::connect_timeout(&addr, Duration::from_millis(120)).is_ok()
        });
        if ready {
            return Ok(());
        }
        if Instant::now() >= deadline {
            let tail = read_log_tail(log_path);
            let suffix = if tail.is_empty() {
                String::new()
            } else {
                format!("：{tail}")
            };
            return Err(ClashError::SpawnFailed(format!(
                "等待监听端口就绪超时{suffix}"
            )));
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}

/// Reads the last few hundred characters of the helper log for error context.
fn read_log_tail(path: &Path) -> String {
    let mut text = String::new();
    match std::fs::File::open(path) {
        Ok(mut file) => {
            let _ = file.read_to_string(&mut text);
        }
        Err(_) => return String::new(),
    }
    text.chars()
        .rev()
        .take(500)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>()
        .trim()
        .to_string()
}

/// Returns whether the child is still running, clearing the slot if it exited.
fn ensure_child_running(child: &mut Option<Child>) -> bool {
    let Some(process) = child.as_mut() else {
        return false;
    };
    match process.try_wait() {
        Ok(None) => true,
        _ => {
            stop_child(child);
            false
        }
    }
}

/// Kills and reaps a child process if present.
fn stop_child(child: &mut Option<Child>) {
    if let Some(mut process) = child.take() {
        let _ = process.kill();
        let _ = process.wait();
    }
}

/// Probes every listener concurrently against Bilibili and deduplicates by exit IP.
fn probe_nodes(bindings: &[ListenerBinding]) -> Vec<HealthyProxy> {
    let results = Mutex::new(Vec::<(usize, String, String)>::new());
    std::thread::scope(|scope| {
        for (index, binding) in bindings.iter().enumerate() {
            let results = &results;
            scope.spawn(move || {
                let url = format!("http://127.0.0.1:{}", binding.port);
                if let Some(exit_ip) = probe_listener(&url) {
                    results
                        .lock()
                        .unwrap_or_else(|poisoned| poisoned.into_inner())
                        .push((index, binding.node_name.clone(), exit_ip));
                }
            });
        }
    });
    let mut collected = results
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    collected.sort_by_key(|(index, _, _)| *index);
    let mut seen_ips = HashSet::new();
    let mut healthy = Vec::new();
    for (index, node_name, exit_ip) in collected {
        if !seen_ips.insert(exit_ip.clone()) {
            continue;
        }
        let port = bindings[index].port;
        healthy.push(HealthyProxy {
            url: format!("http://127.0.0.1:{port}"),
            node_name,
            exit_ip,
        });
    }
    healthy
}

/// Performs one Bilibili zone request through a local listener and returns
/// the observed exit IP when the proxy reaches Bilibili successfully.
fn probe_listener(url: &str) -> Option<String> {
    let proxy = ureq::Proxy::new(url).ok()?;
    let agent = ureq::AgentBuilder::new()
        .timeout(PROBE_TIMEOUT)
        .user_agent(BROWSER_UA)
        .proxy(proxy)
        .build();
    let response = agent.get(PROBE_URL).call().ok()?;
    if response.status() != 200 {
        return None;
    }
    let body = response.into_string().ok()?;
    let data: serde_json::Value = serde_json::from_str(&body).ok()?;
    let addr = data.pointer("/data/addr").and_then(|v| v.as_str())?.trim();
    if addr.is_empty() {
        None
    } else {
        Some(addr.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a small sample Clash profile string for parser/config tests.
    fn sample_profile() -> &'static str {
        r#"
mixed-port: 7890
interface-name: en0
proxies:
  - name: Traffic Reset
    type: anytls
    server: node.example
    port: 443
    password: secret
  - name: HK 01
    type: anytls
    server: node.example
    port: 443
    password: secret
  - name: HK 02
    type: anytls
    server: node.example
    port: 8443
    password: secret
  - name: SG 01
    type: anytls
    server: sg.example
    port: 443
    password: secret
"#
    }

    /// Verifies duplicate endpoints are collapsed while distinct nodes remain.
    #[test]
    fn parse_profile_dedupes_same_endpoint_and_keeps_distinct_nodes() {
        let parsed = parse_clash_profile(sample_profile()).unwrap();
        assert_eq!(parsed.proxies.len(), 3);
        assert_eq!(parsed.interface_name.as_deref(), Some("en0"));
        let names: Vec<&str> = parsed
            .proxies
            .iter()
            .filter_map(|proxy| proxy.as_mapping())
            .filter_map(|map| mapping_get(map, "name"))
            .filter_map(YamlValue::as_str)
            .collect();
        assert_eq!(names, vec!["Traffic Reset", "HK 02", "SG 01"]);
    }

    /// Verifies limiting the parsed profile caps listeners in profile order.
    #[test]
    fn parse_profile_limited_caps_nodes_in_profile_order() {
        let parsed = parse_clash_profile_limited(sample_profile(), 2).unwrap();
        let names: Vec<&str> = parsed
            .proxies
            .iter()
            .filter_map(|proxy| proxy.as_mapping())
            .filter_map(|map| mapping_get(map, "name"))
            .filter_map(YamlValue::as_str)
            .collect();
        assert_eq!(names, vec!["Traffic Reset", "HK 02"]);
        assert_eq!(parse_clash_profile_limited(sample_profile(), 0).unwrap().proxies.len(), 1);
        assert_eq!(DEFAULT_MAX_CLASH_PROXY_PORTS, 3);
    }

    /// Verifies profiles without usable inline proxies return `NoProxies`.
    #[test]
    fn parse_profile_rejects_missing_or_empty_proxies() {
        assert_eq!(
            parse_clash_profile("port: 7890\n").unwrap_err(),
            ClashError::NoProxies
        );
        assert_eq!(
            parse_clash_profile("proxies: []\n").unwrap_err(),
            ClashError::NoProxies
        );
        assert!(matches!(
            parse_clash_profile("proxies: ["),
            Err(ClashError::InvalidConfig(_))
        ));
    }

    /// Creates a unique temporary directory for Clash manager error tests.
    fn temp_test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("btb-clash-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Verifies missing config and binary paths surface the expected errors.
    #[test]
    fn manager_reports_missing_config_and_binary() {
        let dir = temp_test_dir("missing");
        let missing = dir.join("missing.yaml");
        let manager = ClashManager::with_executables(dir.clone(), Some(missing.clone()), None);
        assert_eq!(
            manager.proxy_pool().unwrap_err(),
            ClashError::ConfigNotFound
        );
        std::fs::write(&missing, sample_profile()).unwrap();
        let manager = ClashManager::with_executables(
            dir.clone(),
            Some(missing),
            Some(dir.join("missing-mihomo")),
        );
        assert_eq!(
            manager.proxy_pool().unwrap_err(),
            ClashError::BinaryNotFound
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Verifies generated auxiliary config has one loopback HTTP listener per node.
    #[test]
    fn aux_config_contains_isolated_http_listeners() {
        let parsed = parse_clash_profile(sample_profile()).unwrap();
        let bindings = build_bindings(&parsed.proxies).unwrap();
        assert_eq!(bindings.len(), 3);
        let yaml =
            build_aux_config(&parsed.proxies, &bindings, parsed.interface_name.as_deref()).unwrap();
        let value: YamlValue = serde_yaml_ng::from_str(&yaml).unwrap();
        let map = value.as_mapping().unwrap();
        assert_eq!(
            mapping_get(map, "mixed-port").and_then(YamlValue::as_u64),
            Some(0)
        );
        assert!(mapping_get(map, "tun").is_none());
        assert_eq!(
            mapping_get(map, "interface-name").and_then(YamlValue::as_str),
            Some("en0")
        );
        let listeners = mapping_get(map, "listeners")
            .and_then(YamlValue::as_sequence)
            .unwrap();
        assert_eq!(listeners.len(), 3);
        for (listener, binding) in listeners.iter().zip(&bindings) {
            let listener = listener.as_mapping().unwrap();
            assert_eq!(
                mapping_get(listener, "type").and_then(YamlValue::as_str),
                Some("http")
            );
            assert_eq!(
                mapping_get(listener, "listen").and_then(YamlValue::as_str),
                Some("127.0.0.1")
            );
            assert_eq!(
                mapping_get(listener, "port").and_then(YamlValue::as_u64),
                Some(binding.port as u64)
            );
            assert_eq!(
                mapping_get(listener, "proxy").and_then(YamlValue::as_str),
                Some(binding.node_name.as_str())
            );
        }
    }
}
