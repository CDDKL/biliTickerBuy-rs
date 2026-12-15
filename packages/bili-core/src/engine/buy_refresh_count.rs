//! Random-count scheduler for periodic project re-checks inside the buy loop
//! (port of the refresh counter in `task/buy.py::buy_stream`).
//!
//! The scheduled path and the `100001` maintenance path share one counter:
//! reaching the drawn target triggers a project detail refresh and resets the
//! counter, while a `100001` response resets the counter without triggering a
//! scheduled refresh.

/// Default minimum number of create attempts between project re-checks.
pub const DEFAULT_REFRESH_INTERVAL_MIN_COUNT: i64 = 10;
/// Default maximum number of create attempts between project re-checks.
pub const DEFAULT_REFRESH_INTERVAL_MAX_COUNT: i64 = 30;

/// Tracks how many create attempts remain before the next scheduled project
/// detail re-check and redraws a random target after every reset.
#[derive(Debug, Clone)]
pub struct RefreshCountScheduler {
    min_count: i64,
    max_count: i64,
    enabled: bool,
    counter: i64,
    target: Option<i64>,
}

impl RefreshCountScheduler {
    /// Creates a scheduler from configured inclusive min/max attempt counts.
    /// Scheduling is disabled when `max_count <= 0` or `min_count > max_count`.
    pub fn new(min_count: i64, max_count: i64) -> Self {
        let min_count = min_count.max(0);
        let max_count = max_count.max(0);
        let enabled = max_count > 0 && min_count <= max_count;
        let target = enabled.then(|| fastrand::i64(min_count..=max_count));
        Self {
            min_count,
            max_count,
            enabled,
            counter: 0,
            target,
        }
    }

    /// Returns whether scheduled re-checks are enabled.
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// Returns the current attempt count since the last reset.
    pub fn counter(&self) -> i64 {
        self.counter
    }

    /// Returns the current drawn target, or `None` when disabled.
    pub fn target(&self) -> Option<i64> {
        self.target
    }

    /// Resets the counter and redraws the next target (shared by both paths).
    pub fn reset(&mut self) {
        self.counter = 0;
        if self.enabled {
            self.target = Some(fastrand::i64(self.min_count..=self.max_count));
        }
    }

    /// Handles the `100001` maintenance path by resetting the shared counter.
    pub fn on_100001(&mut self) {
        self.reset();
    }

    /// Records one create attempt; returns `true` when a re-check should run.
    pub fn tick(&mut self) -> bool {
        if !self.enabled {
            return false;
        }
        let Some(target) = self.target else {
            return false;
        };
        self.counter += 1;
        if self.counter >= target {
            self.reset();
            return true;
        }
        false
    }
}

impl Default for RefreshCountScheduler {
    /// Uses the production 10..30 create-attempt interval.
    fn default() -> Self {
        Self::new(
            DEFAULT_REFRESH_INTERVAL_MIN_COUNT,
            DEFAULT_REFRESH_INTERVAL_MAX_COUNT,
        )
    }
}
