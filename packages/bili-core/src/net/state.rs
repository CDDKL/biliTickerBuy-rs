//! Per-proxy health state and cooldown registry (port of
//! `util/proxy/ProxyState.py`).

use std::collections::VecDeque;
use std::time::{SystemTime, UNIX_EPOCH};

/// Returns the current Unix timestamp in seconds as a float.
fn now_seconds() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

/// Runtime health statistics for a single proxy endpoint.
#[derive(Debug, Clone)]
pub struct ProxyStateEntry {
    pub raw_proxy: String,
    pub display_name: String,
    pub cooldown_until: f64,
    pub total_failures: u32,
    pub total_successes: u32,
    pub last_reason: String,
    pub recent_failures: VecDeque<f64>,
}

impl ProxyStateEntry {
    /// Creates a fresh state entry with no failures or cooldown.
    fn new(raw_proxy: String, display_name: String) -> Self {
        Self {
            raw_proxy,
            display_name,
            cooldown_until: 0.0,
            total_failures: 0,
            total_successes: 0,
            last_reason: String::new(),
            recent_failures: VecDeque::new(),
        }
    }

    /// Returns whether the proxy's cooldown has expired at `now` (defaults to
    /// the current wall clock when `None`).
    pub fn is_available(&self, now: Option<f64>) -> bool {
        let current = now.unwrap_or_else(now_seconds);
        current >= self.cooldown_until
    }

    /// Returns whole seconds left in cooldown, clamped to zero.
    pub fn cooldown_remaining(&self, now: Option<f64>) -> i64 {
        let current = now.unwrap_or_else(now_seconds);
        ((self.cooldown_until - current).max(0.0)) as i64
    }
}

/// Registry holding health state for all proxies in a pool.
#[derive(Debug, Clone)]
pub struct ProxyStateRegistry {
    pub failure_threshold: u32,
    pub failure_window_seconds: f64,
    pub cooldown_seconds: f64,
    pub current_index: usize,
    pub states: Vec<ProxyStateEntry>,
}

impl ProxyStateRegistry {
    /// Builds a registry for `proxy_list`, masking each proxy with
    /// `mask_proxy` for display.
    pub fn new<F>(
        proxy_list: &[String],
        mask_proxy: F,
        failure_threshold: u32,
        failure_window_seconds: f64,
        cooldown_seconds: f64,
    ) -> Self
    where
        F: Fn(&str) -> String,
    {
        let states = proxy_list
            .iter()
            .map(|proxy| {
                let masked = mask_proxy(proxy);
                let display_name = if masked.is_empty() {
                    proxy.clone()
                } else {
                    masked
                };
                ProxyStateEntry::new(proxy.clone(), display_name)
            })
            .collect();
        Self {
            failure_threshold: failure_threshold.max(1),
            failure_window_seconds: failure_window_seconds.max(1.0),
            cooldown_seconds: cooldown_seconds.max(1.0),
            current_index: 0,
            states,
        }
    }

    /// Selects the active proxy index, failing when out of range.
    pub fn set_current_index(&mut self, index: usize) -> Result<(), String> {
        if index >= self.states.len() {
            return Err("proxy index out of range".to_string());
        }
        self.current_index = index;
        Ok(())
    }

    /// Returns the currently selected state entry.
    pub fn current_state(&self) -> &ProxyStateEntry {
        &self.states[self.current_index]
    }

    /// Returns the masked display name of the current proxy.
    pub fn current_display_name(&self) -> String {
        self.current_state().display_name.clone()
    }

    /// Records a successful request for the current proxy and clears recent
    /// failures.
    pub fn record_current_success(&mut self) {
        let state = &mut self.states[self.current_index];
        state.total_successes += 1;
        state.recent_failures.clear();
    }

    /// Records a failure at `now` for the current proxy; returns `true` when
    /// the failure threshold is reached and cooldown is applied.
    pub fn record_current_failure_at(&mut self, reason: &str, now: f64) -> bool {
        let failure_window = self.failure_window_seconds;
        let threshold = self.failure_threshold;
        let cooldown = self.cooldown_seconds;
        let state = &mut self.states[self.current_index];
        state.total_failures += 1;
        state.last_reason = reason.to_string();
        state.recent_failures.push_back(now);
        let window_start = now - failure_window;
        while let Some(front) = state.recent_failures.front() {
            if *front < window_start {
                state.recent_failures.pop_front();
            } else {
                break;
            }
        }
        if state.recent_failures.len() < threshold as usize {
            return false;
        }
        state.cooldown_until = state.cooldown_until.max(now + cooldown);
        state.recent_failures.clear();
        true
    }

    /// Records a failure at the current wall-clock time.
    pub fn record_current_failure(&mut self, reason: &str) -> bool {
        self.record_current_failure_at(reason, now_seconds())
    }

    /// Counts proxies whose cooldown has expired.
    pub fn available_count(&self, now: Option<f64>) -> usize {
        let current = now.unwrap_or_else(now_seconds);
        self.states
            .iter()
            .filter(|state| state.is_available(Some(current)))
            .count()
    }

    /// Counts proxies currently in cooldown.
    pub fn cooldown_count(&self, now: Option<f64>) -> usize {
        self.states.len() - self.available_count(now)
    }

    /// Returns whether at least one proxy is available.
    pub fn has_available_proxy(&self, now: Option<f64>) -> bool {
        self.available_count(now) > 0
    }

    /// Returns whether the currently selected proxy is out of cooldown.
    pub fn is_current_available(&self, now: Option<f64>) -> bool {
        self.current_state().is_available(now)
    }

    /// Switches to the next available proxy in round-robin order.
    pub fn switch_to_next_available(&mut self) -> bool {
        let now = now_seconds();
        if self.states.len() <= 1 {
            return false;
        }
        for offset in 1..self.states.len() {
            let next_index = (self.current_index + offset) % self.states.len();
            if self.states[next_index].is_available(Some(now)) {
                self.current_index = next_index;
                return true;
            }
        }
        false
    }

    /// Ensures the current proxy is available, rotating if needed.
    pub fn ensure_current_available(&mut self) -> bool {
        if self.is_current_available(None) {
            return true;
        }
        self.switch_to_next_available()
    }

    /// Returns a compact status line describing the current proxy and pool.
    pub fn current_status_text(&self) -> String {
        format!(
            "{} | 可用 {}/{} | 冷却 {}",
            self.current_display_name(),
            self.available_count(None),
            self.states.len(),
            self.cooldown_count(None)
        )
    }

    /// Describes every proxy in the pool with availability or cooldown text.
    pub fn describe_all_states(&self) -> String {
        let now = now_seconds();
        let mut parts = Vec::new();
        for (index, state) in self.states.iter().enumerate() {
            let mut label = state.display_name.clone();
            if index == self.current_index {
                label.push_str("(当前)");
            }
            let status = if state.is_available(Some(now)) {
                "可用".to_string()
            } else {
                format!("冷却 {} 秒", state.cooldown_remaining(Some(now)))
            };
            parts.push(format!("{label}:{status}"));
        }
        parts.join("；")
    }
}
