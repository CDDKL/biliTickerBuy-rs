//! GitHub release discovery (port of `app_update.py`) plus local self-update
//! installation. Versions follow PEP 440 (via `pep440_rs`) to stay identical to
//! the Python `packaging` semantics.
mod install;
use crate::net::BiliClient;
pub use install::*;
use pep440_rs::Version;
use serde::Serialize;
use serde_json::Value;
use std::str::FromStr;

pub const GITHUB_RELEASES_API: &str =
    "https://api.github.com/repos/CDDKL/biliTickerBuy-rs/releases";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum Channel {
    Stable,
    Prerelease,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Asset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag_name: String,
    pub name: String,
    pub html_url: String,
    pub body: String,
    pub prerelease: bool,
    pub published_at: String,
    pub assets: Vec<Asset>,
}

pub fn normalize_version(v: &str) -> Result<Version, String> {
    let c = v.trim();
    let c = c.strip_prefix(['v', 'V']).unwrap_or(c);
    Version::from_str(c).map_err(|_| format!("无法识别版本号：{v}"))
}

fn s(v: &Value, k: &str) -> String {
    v.get(k)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

pub fn select_update(
    releases: &[Value],
    current: &str,
    channel: Channel,
) -> Result<Option<ReleaseInfo>, String> {
    let cur = normalize_version(current)?;
    let best = releases
        .iter()
        .filter(|r| !r.get("draft").and_then(Value::as_bool).unwrap_or(false))
        .filter_map(|r| normalize_version(&s(r, "tag_name")).ok().map(|v| (v, r)))
        .filter(|(v, r)| {
            channel == Channel::Prerelease
                || !(r
                    .get("prerelease")
                    .and_then(Value::as_bool)
                    .unwrap_or(false)
                    || v.any_prerelease())
        })
        .filter(|(v, _)| *v > cur)
        .max_by(|a, b| a.0.cmp(&b.0));
    Ok(best.map(|(v, r)| ReleaseInfo {
        version: v.to_string(),
        tag_name: s(r, "tag_name"),
        name: Some(s(r, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| s(r, "tag_name")),
        html_url: s(r, "html_url"),
        body: s(r, "body"),
        prerelease: r
            .get("prerelease")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            || v.any_prerelease(),
        published_at: s(r, "published_at"),
        assets: r
            .get("assets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|a| !s(a, "name").is_empty() && !s(a, "browser_download_url").is_empty())
            .map(|a| Asset {
                name: s(a, "name"),
                browser_download_url: s(a, "browser_download_url"),
                size: a.get("size").and_then(Value::as_u64).unwrap_or(0),
            })
            .collect(),
    }))
}

/// GET the releases list from `url` (default [`GITHUB_RELEASES_API`]).
pub fn fetch_update(
    client: &BiliClient,
    url: &str,
    current: &str,
    channel: Channel,
) -> Result<Option<ReleaseInfo>, String> {
    let ua = format!("biliTickerBuy/{current}");
    let r = client
        .get_with(
            url,
            &[
                ("Accept", "application/vnd.github+json"),
                ("User-Agent", &ua),
                ("X-GitHub-Api-Version", "2022-11-28"),
            ],
        )
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| e.to_string())?;
    let list = r.as_array().ok_or("GitHub 返回了无法识别的版本列表。")?;
    select_update(list, current, channel)
}
