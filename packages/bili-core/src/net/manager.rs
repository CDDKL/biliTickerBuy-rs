//! Proxy pool parsing, masking, rotation and health tracking (port of
//! `util/proxy/ProxyManager.py`).

use crate::net::state::ProxyStateRegistry;
use std::collections::HashSet;

/// Manages a proxy pool, its rotation index and per-proxy cooldown state.
#[derive(Debug, Clone)]
pub struct ProxyManager {
    pub proxy_list: Vec<String>,
    pub state_registry: ProxyStateRegistry,
}

impl ProxyManager {
    /// Creates a manager from a comma-separated proxy string; errors when no
    /// usable proxy remains.
    pub fn new(
        proxy_string: &str,
        failure_threshold: u32,
        cooldown_seconds: f64,
    ) -> Result<Self, String> {
        let proxy_list = Self::parse_proxy_list(Some(proxy_string), false);
        if proxy_list.is_empty() {
            return Err("at least have none proxy".to_string());
        }
        let state_registry = ProxyStateRegistry::new(
            &proxy_list,
            Self::mask_proxy_value,
            failure_threshold,
            45.0,
            cooldown_seconds,
        );
        Ok(Self {
            proxy_list,
            state_registry,
        })
    }

    /// Returns the current proxy-list index.
    pub fn now_proxy_idx(&self) -> usize {
        self.state_registry.current_index
    }

    /// Sets the current proxy-list index, failing when out of range.
    pub fn set_now_proxy_idx(&mut self, index: usize) -> Result<(), String> {
        self.state_registry.set_current_index(index)
    }

    /// Trims a proxy value and maps direct markers to `none`.
    pub fn normalize_proxy_value(proxy: &str) -> String {
        let proxy = proxy.trim();
        if proxy.is_empty() {
            return String::new();
        }
        let lowered = proxy.to_lowercase();
        if lowered == "none" || lowered == "direct" {
            return "none".to_string();
        }
        proxy.to_string()
    }

    /// Splits a comma-separated proxy string into a deduplicated pool list.
    pub fn parse_proxy_list(
        proxy_string: Option<&str>,
        include_direct_fallback: bool,
    ) -> Vec<String> {
        let mut parsed: Vec<String> = Vec::new();
        if let Some(text) = proxy_string {
            for item in text.split(',') {
                if item.trim().is_empty() {
                    continue;
                }
                parsed.push(Self::normalize_proxy_value(item));
            }
        }
        let mut normalized = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for item in parsed {
            if item.is_empty() {
                continue;
            }
            let key = item.to_lowercase();
            if !seen.insert(key) {
                continue;
            }
            normalized.push(item);
        }
        if include_direct_fallback && !seen.contains("none") {
            normalized.insert(0, "none".to_string());
        }
        normalized
    }

    /// Masks a proxy's credentials for display.
    pub fn mask_proxy_value(proxy: &str) -> String {
        let proxy = proxy.trim();
        if proxy.is_empty() {
            return String::new();
        }
        let lowered = proxy.to_lowercase();
        if lowered == "none" || lowered == "direct" {
            return "直连".to_string();
        }
        let Some((scheme, remainder)) = proxy.split_once("://") else {
            return proxy.to_string();
        };
        let Some((_, host_part)) = remainder.rsplit_once('@') else {
            return proxy.to_string();
        };
        format!("{scheme}://***:***@{host_part}")
    }

    /// Masks every proxy in a comma-separated proxy string.
    pub fn mask_proxy_string(proxy_string: Option<&str>) -> String {
        let proxies = Self::parse_proxy_list(proxy_string, false);
        proxies
            .iter()
            .map(|p| Self::mask_proxy_value(p))
            .filter(|p| !p.is_empty())
            .collect::<Vec<_>>()
            .join(",")
    }

    /// Returns the raw current proxy (`"none"` for direct connections).
    pub fn current_proxy(&self) -> &str {
        &self.proxy_list[self.now_proxy_idx()]
    }

    /// Returns the masked display form of the current proxy.
    pub fn current_proxy_display(&self) -> String {
        Self::mask_proxy_value(self.current_proxy())
    }

    /// Returns the compact current proxy and pool status text.
    pub fn current_proxy_status(&self) -> String {
        self.state_registry.current_status_text()
    }

    /// Returns the per-proxy availability description for the entire pool.
    pub fn proxy_pool_status(&self) -> String {
        self.state_registry.describe_all_states()
    }

    /// Replaces the pool with a new comma-separated proxy string, resetting
    /// health state and keeping the configured thresholds.
    pub fn replace_proxy_list(&mut self, proxy_string: &str) -> Result<(), String> {
        let proxy_list = Self::parse_proxy_list(Some(proxy_string), false);
        if proxy_list.is_empty() {
            return Err("at least have none proxy".to_string());
        }
        let state_registry = ProxyStateRegistry::new(
            &proxy_list,
            Self::mask_proxy_value,
            self.state_registry.failure_threshold,
            self.state_registry.failure_window_seconds,
            self.state_registry.cooldown_seconds,
        );
        self.proxy_list = proxy_list;
        self.state_registry = state_registry;
        Ok(())
    }

    /// Captures the current proxy index for later restoration.
    pub fn snapshot(&self) -> usize {
        self.now_proxy_idx()
    }

    /// Restores a previously captured proxy index.
    pub fn restore(&mut self, index: usize) -> Result<(), String> {
        self.set_now_proxy_idx(index)
    }

    /// Rotates to the next available proxy, returning whether it changed.
    pub fn rotate(&mut self) -> bool {
        self.state_registry.switch_to_next_available()
    }

    /// Ensures the current proxy is not cooling down, rotating if needed.
    pub fn ensure_current_available(&mut self) -> bool {
        self.state_registry.ensure_current_available()
    }

    /// Returns whether at least one proxy is currently available.
    pub fn has_available_proxy(&self) -> bool {
        self.state_registry.has_available_proxy(None)
    }

    /// Returns whether the current proxy is available.
    pub fn is_current_proxy_available(&self) -> bool {
        self.state_registry.is_current_available(None)
    }

    /// Marks the current proxy as having succeeded.
    pub fn mark_current_success(&mut self) {
        self.state_registry.record_current_success();
    }

    /// Marks the current proxy as failed; returns `true` if it entered
    /// cooldown.
    pub fn mark_current_failure(&mut self, reason: &str) -> bool {
        self.state_registry.record_current_failure(reason)
    }
}

/// Builds the per-task proxy list from a configured proxy string, optionally
/// prepending the direct connection marker (`none`) as a usable egress.
pub fn build_task_proxy_list(proxy_string: Option<&str>, include_direct: bool) -> Vec<String> {
    let proxies: Vec<String> = ProxyManager::parse_proxy_list(proxy_string, false)
        .into_iter()
        .filter(|proxy| proxy.to_lowercase() != "none")
        .collect();
    if include_direct {
        let mut out = Vec::with_capacity(proxies.len() + 1);
        out.push("none".to_string());
        out.extend(proxies);
        return out;
    }
    proxies
}
