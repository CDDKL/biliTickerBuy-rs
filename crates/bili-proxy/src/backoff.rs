//! Exponential backoff helper for proxy pool exhaustion (port of
//! `util/proxy/ProxyBackoff.py`).

/// Tracks exhaustion rounds and computes capped exponential backoff delays.
#[derive(Debug, Clone)]
pub struct ProxyBackoff {
    pub base_seconds: i64,
    pub factor: f64,
    pub max_seconds: i64,
    pub exhausted_rounds: u32,
    pub notification_sent: bool,
}

impl ProxyBackoff {
    /// Creates a backoff starting at `base_seconds` with `factor` growth and a
    /// `max_seconds` cap.
    pub fn new(base_seconds: i64, factor: f64, max_seconds: i64) -> Self {
        let base_seconds = base_seconds.max(1);
        let max_seconds = max_seconds.max(base_seconds);
        Self {
            base_seconds,
            factor: factor.max(1.0),
            max_seconds,
            exhausted_rounds: 0,
            notification_sent: false,
        }
    }

    /// Returns the next delay in seconds (capped at `max_seconds`) and
    /// increments the exhausted-round counter.
    pub fn next_delay_seconds(&mut self) -> i64 {
        let delay = ((self.base_seconds as f64) * self.factor.powi(self.exhausted_rounds as i32))
            .round() as i64;
        self.exhausted_rounds += 1;
        delay.min(self.max_seconds)
    }

    /// Resets round counting and notification state.
    pub fn reset(&mut self) {
        self.exhausted_rounds = 0;
        self.notification_sent = false;
    }

    /// Returns `true` only on the first exhaustion notification until reset.
    pub fn should_notify(&mut self) -> bool {
        if self.notification_sent {
            return false;
        }
        self.notification_sent = true;
        true
    }
}
