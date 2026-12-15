//! Per-task Clash node listener selection and normalization.
use crate::error::{bad, ApiError};
use crate::models::TaskEntry;
use crate::services::settings::load_runtime_settings;
use crate::state::AppState;
use crate::util::now_ms;
use bili_core::net::DEFAULT_MAX_CLASH_PROXY_PORTS;
use std::collections::{BTreeMap, HashSet};

/// Reads the configured maximum number of Clash proxy listeners (1..=64).
pub fn clash_proxy_max_ports(s: &AppState) -> usize {
    let settings = load_runtime_settings(s);
    let value = settings.clash_proxy_max_ports;
    if value <= 0 {
        DEFAULT_MAX_CLASH_PROXY_PORTS
    } else {
        value.clamp(1, 64) as usize
    }
}

/// Picks a healthy Clash node listener for one account's task, normalizes any
/// stale saved Clash assignments to the capped pool, and returns the persisted
/// listener URL plus a single-item proxy list.
pub fn pick_clash_proxy(
    s: &AppState,
    account_uid: &str,
    exclude_task_id: Option<u64>,
    existing_url: Option<&str>,
) -> Result<(String, Vec<String>), ApiError> {
    let max_ports = clash_proxy_max_ports(s);
    let pool =
        s.0.clash
            .proxy_pool_with_limit(max_ports)
            .map_err(|e| bad(e.to_string()))?;
    let mut tasks = s.0.tasks.lock().unwrap();
    normalize_saved_clash_assignments(&mut tasks, &pool, max_ports, exclude_task_id);
    select_clash_proxy(
        &pool,
        &tasks,
        max_ports,
        account_uid,
        exclude_task_id,
        existing_url,
    )
    .map_err(bad)
}

/// Reassigns saved Clash tasks whose listener URLs fall outside the capped
/// pool or conflict with their account mapping. Active tasks are processed
/// first so running/queued tasks keep their existing in-cap URLs.
pub fn normalize_saved_clash_assignments(
    tasks: &mut BTreeMap<u64, TaskEntry>,
    pool: &[String],
    max_ports: usize,
    exclude_task_id: Option<u64>,
) {
    let capped = &pool[..pool.len().min(max_ports.max(1))];
    if capped.is_empty() {
        return;
    }
    let mut ids: Vec<u64> = tasks
        .values()
        .filter(|task| task.use_clash_proxy && Some(task.id) != exclude_task_id)
        .map(|task| task.id)
        .collect();
    ids.sort_by_key(|id| {
        let task = &tasks[id];
        let active = matches!(task.status.as_str(), "running" | "queued");
        (if active { 0 } else { 1 }, *id)
    });
    for id in ids {
        let Some(mut task) = tasks.remove(&id) else {
            continue;
        };
        if let Ok((url, _)) = select_clash_proxy(
            pool,
            tasks,
            max_ports,
            &task.account_uid,
            Some(id),
            task.clash_proxy_url.as_deref(),
        ) {
            if task.clash_proxy_url.as_deref() != Some(url.as_str()) {
                task.clash_proxy_url = Some(url);
                task.updated_at = now_ms();
            }
        }
        tasks.insert(id, task);
    }
}

/// Selects a healthy Clash listener URL within the `max_ports` cap. Accounts
/// keep a deterministic sticky listener port; when there are more accounts or
/// tasks than ports, the least-used port (preferring ones with no active task,
/// then fewer distinct accounts, then fewer total tasks, then pool order) is
/// reused. `existing_url` is retained when still healthy, in-cap, and either
/// assigned to the same account or unused by other Clash tasks.
pub fn select_clash_proxy(
    pool: &[String],
    tasks: &BTreeMap<u64, TaskEntry>,
    max_ports: usize,
    account_uid: &str,
    exclude_task_id: Option<u64>,
    existing_url: Option<&str>,
) -> Result<(String, Vec<String>), &'static str> {
    let capped = &pool[..pool.len().min(max_ports.max(1))];
    if capped.is_empty() {
        return Err("Clash 节点均不可用（无法连接 B 站），请检查节点或订阅");
    }
    let mut total = vec![0usize; capped.len()];
    let mut active = vec![0usize; capped.len()];
    let mut distinct_accounts: Vec<HashSet<&str>> = vec![HashSet::new(); capped.len()];
    let mut own_account_usage = vec![0usize; capped.len()];
    let account_uid = account_uid.trim();
    for task in tasks.values() {
        if !task.use_clash_proxy || Some(task.id) == exclude_task_id {
            continue;
        }
        let Some(url) = task.clash_proxy_url.as_deref() else {
            continue;
        };
        let Some(index) = capped.iter().position(|candidate| candidate == url) else {
            continue;
        };
        total[index] += 1;
        if matches!(task.status.as_str(), "running" | "queued") {
            active[index] += 1;
        }
        let task_uid = task.account_uid.trim();
        if !task_uid.is_empty() {
            distinct_accounts[index].insert(task_uid);
            if task_uid == account_uid {
                own_account_usage[index] += 1;
            }
        }
    }
    let existing_index = existing_url.and_then(|url| {
        capped
            .iter()
            .position(|candidate| candidate.as_str() == url)
    });
    if !account_uid.is_empty() {
        let max_own = own_account_usage.iter().copied().max().unwrap_or(0);
        if max_own > 0 {
            let index = existing_index
                .filter(|&index| own_account_usage[index] == max_own)
                .unwrap_or_else(|| {
                    own_account_usage
                        .iter()
                        .position(|&count| count == max_own)
                        .expect("non-zero own usage exists")
                });
            let chosen = capped[index].clone();
            return Ok((chosen.clone(), vec![chosen]));
        }
    }
    if let Some(index) = existing_index {
        if total[index] == 0 {
            let chosen = capped[index].clone();
            return Ok((chosen.clone(), vec![chosen]));
        }
    }
    let index = (0..capped.len())
        .min_by_key(|&index| {
            (
                active[index],
                distinct_accounts[index].len(),
                total[index],
                index,
            )
        })
        .expect("capped pool is non-empty");
    let chosen = capped[index].clone();
    Ok((chosen.clone(), vec![chosen]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds a minimal persisted task used to exercise Clash node allocation.
    fn clash_task_full(
        id: u64,
        account_uid: &str,
        status: &str,
        use_clash_proxy: bool,
        url: Option<&str>,
    ) -> TaskEntry {
        TaskEntry {
            id,
            name: format!("task-{id}"),
            account_uid: account_uid.to_string(),
            account_name: account_uid.to_string(),
            project_input: String::new(),
            date: None,
            project_id: 0,
            project_url: String::new(),
            project_name: String::new(),
            ticket_display: String::new(),
            sale_start: String::new(),
            ticket_index: 0,
            buyer_indices: Vec::new(),
            address_index: 0,
            buyer: String::new(),
            tel: String::new(),
            time_start: String::new(),
            interval_ms: 0,
            retry_limit: 0,
            max_rounds: None,
            notify: false,
            prearm: false,
            use_clash_proxy,
            clash_proxy_url: url.map(str::to_string),
            created_at: 0,
            updated_at: 0,
            status: status.into(),
            result: None,
            running: None,
        }
    }

    /// Builds an idle/empty-account Clash task fixture.
    fn clash_task(id: u64, use_clash_proxy: bool, url: Option<&str>) -> TaskEntry {
        clash_task_full(id, "", "idle", use_clash_proxy, url)
    }

    /// Returns a three-listener test pool ordered deterministically.
    fn three_port_pool() -> Vec<String> {
        vec![
            "http://127.0.0.1:1001".to_string(),
            "http://127.0.0.1:1002".to_string(),
            "http://127.0.0.1:1003".to_string(),
        ]
    }

    /// Verifies new tasks pick the least-used healthy Clash listener URL.
    #[test]
    fn select_clash_proxy_prefers_least_used_node() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        tasks.insert(2, clash_task(2, false, Some("http://127.0.0.1:1002")));
        tasks.insert(3, clash_task(3, true, None));
        let (url, proxies) = select_clash_proxy(&pool, &tasks, 3, "", None, None).unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
        assert_eq!(proxies, vec!["http://127.0.0.1:1002"]);
    }

    /// Verifies restarting a task keeps its own healthy node when still free.
    #[test]
    fn select_clash_proxy_keeps_existing_unused_url() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        let (url, _) =
            select_clash_proxy(&pool, &tasks, 3, "", Some(1), Some("http://127.0.0.1:1001"))
                .unwrap();
        assert_eq!(url, "http://127.0.0.1:1001");
    }

    /// Verifies a stored URL conflicting with another task or missing from the
    /// healthy pool falls back to the least-used healthy node.
    #[test]
    fn select_clash_proxy_replaces_conflicting_or_stale_url() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(1, clash_task(1, true, Some("http://127.0.0.1:1001")));
        tasks.insert(2, clash_task(2, true, Some("http://127.0.0.1:1001")));
        let (url, _) =
            select_clash_proxy(&pool, &tasks, 3, "", Some(1), Some("http://127.0.0.1:1001"))
                .unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
        let (stale, _) =
            select_clash_proxy(&pool, &tasks, 3, "", Some(1), Some("http://127.0.0.1:9")).unwrap();
        assert_eq!(stale, "http://127.0.0.1:1002");
    }

    /// Verifies distinct accounts receive distinct listeners in deterministic order.
    #[test]
    fn select_clash_proxy_assigns_distinct_ports_to_accounts() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        let (b, _) = select_clash_proxy(&pool, &tasks, 3, "B", None, None).unwrap();
        assert_eq!(b, "http://127.0.0.1:1002");
        tasks.insert(
            2,
            clash_task_full(2, "B", "idle", true, Some("http://127.0.0.1:1002")),
        );
        let (c, _) = select_clash_proxy(&pool, &tasks, 3, "C", None, None).unwrap();
        assert_eq!(c, "http://127.0.0.1:1003");
    }

    /// Verifies every task of one account sticks to the same listener port.
    #[test]
    fn select_clash_proxy_sticks_same_account_to_same_port() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1002")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "B", "running", true, Some("http://127.0.0.1:1001")),
        );
        let (url, _) = select_clash_proxy(&pool, &tasks, 3, "A", None, None).unwrap();
        assert_eq!(url, "http://127.0.0.1:1002");
    }

    /// Verifies the port cap is enforced and overflow reuses ports least-used
    /// while preferring listeners without active tasks.
    #[test]
    fn select_clash_proxy_enforces_cap_and_reuses_least_used_port() {
        let pool = vec![
            "http://127.0.0.1:1001".to_string(),
            "http://127.0.0.1:1002".to_string(),
            "http://127.0.0.1:1003".to_string(),
            "http://127.0.0.1:1004".to_string(),
        ];
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "B", "idle", true, Some("http://127.0.0.1:1002")),
        );
        let (c, _) = select_clash_proxy(&pool, &tasks, 2, "C", None, None).unwrap();
        assert_eq!(c, "http://127.0.0.1:1002");
        // Existing URLs beyond the cap are never retained.
        let (outside, _) =
            select_clash_proxy(&pool, &tasks, 2, "A", None, Some("http://127.0.0.1:1004")).unwrap();
        assert_eq!(outside, "http://127.0.0.1:1001");
        // With all ports active, tie-break by pool order is deterministic.
        let mut active = BTreeMap::new();
        active.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:1001")),
        );
        active.insert(
            2,
            clash_task_full(2, "B", "running", true, Some("http://127.0.0.1:1002")),
        );
        let (overflow, _) = select_clash_proxy(&pool, &active, 2, "C", None, None).unwrap();
        assert_eq!(overflow, "http://127.0.0.1:1001");
    }

    /// Verifies saved tasks are normalized into the capped pool and keep one
    /// listener per account while active tasks retain their in-cap port.
    #[test]
    fn normalize_saved_clash_assignments_respects_cap_and_account_mapping() {
        let pool = three_port_pool();
        let mut tasks = BTreeMap::new();
        tasks.insert(
            1,
            clash_task_full(1, "A", "running", true, Some("http://127.0.0.1:9999")),
        );
        tasks.insert(
            2,
            clash_task_full(2, "A", "idle", true, Some("http://127.0.0.1:1002")),
        );
        tasks.insert(
            3,
            clash_task_full(3, "B", "idle", true, Some("http://127.0.0.1:1003")),
        );
        tasks.insert(
            4,
            clash_task_full(4, "C", "running", true, Some("http://127.0.0.1:1004")),
        );
        normalize_saved_clash_assignments(&mut tasks, &pool, 2, None);
        let a1 = tasks[&1].clash_proxy_url.as_deref().unwrap();
        let a2 = tasks[&2].clash_proxy_url.as_deref().unwrap();
        let c = tasks[&4].clash_proxy_url.as_deref().unwrap();
        assert_eq!(a1, a2);
        assert!(a1 == "http://127.0.0.1:1001" || a1 == "http://127.0.0.1:1002");
        assert!(c == "http://127.0.0.1:1001" || c == "http://127.0.0.1:1002");
        let b = tasks[&3].clash_proxy_url.as_deref().unwrap();
        assert!(b == "http://127.0.0.1:1001" || b == "http://127.0.0.1:1002");
    }

    /// Verifies an empty healthy pool reports a user-facing allocation error.
    #[test]
    fn select_clash_proxy_rejects_empty_pool() {
        let tasks = BTreeMap::new();
        let error = select_clash_proxy(&[], &tasks, 3, "", None, None).unwrap_err();
        assert!(error.contains("Clash 节点均不可用"), "{error}");
    }
}
