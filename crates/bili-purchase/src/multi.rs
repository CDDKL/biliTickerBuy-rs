//! Multi-account planning: spread accounts across proxies and stagger starts.
use serde::Serialize;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AccountPlan {
    pub uid: String,
    pub proxy: Option<String>,
    pub start_delay: Duration,
}

/// Assign proxies round-robin (`None` = direct) and stagger account `i` by `i·stagger`.
/// Returns the plan plus warnings for exit IPs shared by several accounts.
pub fn plan_accounts(
    uids: &[String],
    proxies: &[Option<String>],
    stagger: Duration,
) -> (Vec<AccountPlan>, Vec<String>) {
    let pool: Vec<Option<String>> = if proxies.is_empty() {
        vec![None]
    } else {
        proxies.to_vec()
    };
    let plan: Vec<AccountPlan> = uids
        .iter()
        .enumerate()
        .map(|(i, uid)| AccountPlan {
            uid: uid.clone(),
            proxy: pool[i % pool.len()].clone(),
            start_delay: stagger * i as u32,
        })
        .collect();
    let mut by_ip: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for p in &plan {
        by_ip
            .entry(p.proxy.clone().unwrap_or_else(|| "直连".into()))
            .or_default()
            .push(&p.uid);
    }
    let warnings = by_ip
        .into_iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(ip, v)| {
            format!(
                "{} 个账号共用同一出口 {ip}（{}），容易触发 412/900001 风控，建议增加代理",
                v.len(),
                v.join(", ")
            )
        })
        .collect();
    (plan, warnings)
}
