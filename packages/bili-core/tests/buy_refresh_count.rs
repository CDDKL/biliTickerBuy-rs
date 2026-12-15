//! Port of `tests/test_buy_refresh_count.py`: random create-count scheduler
//! for periodic project detail re-checks.
use bili_core::engine::{
    BuyOptions, RefreshCountScheduler, DEFAULT_REFRESH_INTERVAL_MAX_COUNT,
    DEFAULT_REFRESH_INTERVAL_MIN_COUNT,
};

#[test]
fn trigger_after_target_count_then_resets() {
    let mut sched = RefreshCountScheduler::new(3, 3);
    assert_eq!(sched.target(), Some(3));
    let mut triggered_at = vec![];
    for i in 1..10 {
        if sched.tick() {
            triggered_at.push(i);
        }
    }
    assert_eq!(triggered_at, vec![3, 6, 9]);
    assert_eq!(sched.counter(), 0);
    assert_eq!(sched.target(), Some(3));
}

#[test]
fn fetch_not_concurrent_with_create() {
    let mut sched = RefreshCountScheduler::new(1, 1);
    for _ in 0..5 {
        assert!(sched.tick());
    }
}

#[test]
fn disabled_when_max_zero() {
    let mut sched = RefreshCountScheduler::new(10, 0);
    assert!(!sched.is_enabled());
    for _ in 0..100 {
        assert!(!sched.tick());
    }
}

#[test]
fn disabled_when_min_greater_than_max() {
    let mut sched = RefreshCountScheduler::new(50, 10);
    assert!(!sched.is_enabled());
    for _ in 0..100 {
        assert!(!sched.tick());
    }
}

#[test]
fn test_100001_resets_counter() {
    let mut sched = RefreshCountScheduler::new(5, 5);
    for _ in 0..3 {
        sched.tick();
    }
    assert_eq!(sched.counter(), 3);
    sched.on_100001();
    assert_eq!(sched.counter(), 0);
    let mut triggered = vec![];
    for i in 1..7 {
        if sched.tick() {
            triggered.push(i);
        }
    }
    assert_eq!(triggered, vec![5]);
}

#[test]
fn test_default_config_values() {
    let cfg = BuyOptions::default();
    assert_eq!(cfg.refresh_interval_min_count, 10);
    assert_eq!(cfg.refresh_interval_max_count, 30);
    assert_eq!(DEFAULT_REFRESH_INTERVAL_MIN_COUNT, 10);
    assert_eq!(DEFAULT_REFRESH_INTERVAL_MAX_COUNT, 30);
    let sched = RefreshCountScheduler::default();
    let target = sched.target().unwrap();
    assert!((10..=30).contains(&target));
}
