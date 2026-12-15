//! Request pacing shared by prepare + createV2 (and by several accounts when the
//! same limiter is passed to each [`crate::engine::Buyer`]). The token bucket is the
//! `governor` crate; only the throttle backoff policy below is custom.
use governor::clock::{Clock, DefaultClock};
use governor::{DefaultDirectRateLimiter, Quota, RateLimiter};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Duration;

pub struct SharedLimiter {
    inner: DefaultDirectRateLimiter,
    clock: DefaultClock,
    pub period: Duration,
}

impl SharedLimiter {
    /// One request per `period`, no burst.
    pub fn every(period: Duration) -> Arc<Self> {
        let period = period.max(Duration::from_millis(1));
        let q = Quota::with_period(period)
            .unwrap()
            .allow_burst(NonZeroU32::new(1).unwrap());
        Arc::new(Self {
            inner: RateLimiter::direct(q),
            clock: DefaultClock::default(),
            period,
        })
    }
    /// Block until a token is available.
    pub fn wait(&self) {
        loop {
            match self.inner.check() {
                Ok(()) => return,
                Err(nu) => std::thread::sleep(nu.wait_time_from(self.clock.now())),
            }
        }
    }
}

/// Exponential backoff with jitter for throttling responses (900001 / 412 / 429).
#[derive(Debug, Clone)]
pub struct ThrottleBackoff {
    pub base: Duration,
    pub max: Duration,
    pub streak: u32,
}

impl ThrottleBackoff {
    pub fn new(base: Duration, max: Duration) -> Self {
        Self {
            base,
            max,
            streak: 0,
        }
    }
    pub fn reset(&mut self) {
        self.streak = 0
    }
    /// Next delay: `max(retry_after, base·2^streak)` capped at `max`, plus 0–25% jitter.
    pub fn next(&mut self, retry_after: Option<Duration>) -> Duration {
        let exp = self.base.saturating_mul(1u32 << self.streak.min(16));
        self.streak += 1;
        let d = exp
            .max(retry_after.unwrap_or_default())
            .min(self.max.max(retry_after.unwrap_or_default()));
        d + d.mul_f64(fastrand::f64() * 0.25)
    }
}

/// `Retry-After` in delta-seconds form.
pub fn parse_retry_after(v: Option<&str>) -> Option<Duration> {
    v.and_then(|s| s.trim().parse::<f64>().ok())
        .filter(|s| s.is_finite() && *s >= 0.0)
        .map(Duration::from_secs_f64)
}
