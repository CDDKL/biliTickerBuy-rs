//! Ports of tests/test_app_update.py + extras.
use bili_core::net::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer};
use bili_core::update::*;
use serde_json::{json, Value};

fn rel(tag: &str, pre: bool) -> Value {
    json!({"tag_name": tag, "name": tag, "html_url": format!("https://example.test/{tag}"), "body": "notes", "prerelease": pre, "draft": false,
        "published_at": "2026-06-08T00:00:00Z", "assets": []})
}

#[test]
fn stable_channel_skips_prereleases() {
    let u = select_update(
        &[rel("v2.15.0-beta.1", true), rel("v2.14.17", false)],
        "2.14.16",
        Channel::Stable,
    )
    .unwrap()
    .unwrap();
    assert_eq!(u.version, "2.14.17");
}
#[test]
fn prerelease_channel_selects_newest_version() {
    let u = select_update(
        &[rel("v2.14.17", false), rel("v2.15.0-beta.1", true)],
        "2.14.16",
        Channel::Prerelease,
    )
    .unwrap()
    .unwrap();
    assert_eq!(u.version, "2.15.0b1");
    assert!(u.prerelease);
}
#[test]
fn drafts_invalid_and_older_are_ignored() {
    let mut d = rel("v9.0.0", false);
    d["draft"] = json!(true);
    assert_eq!(
        select_update(
            &[d, rel("garbage", false), rel("v1.0.0", false)],
            "2.0.0",
            Channel::Stable
        )
        .unwrap(),
        None
    );
    assert!(select_update(&[], "not-a-version", Channel::Stable).is_err());
    // tag without prerelease flag but PEP 440 pre version still skipped on stable
    assert_eq!(
        select_update(&[rel("v3.0.0rc1", false)], "2.0.0", Channel::Stable).unwrap(),
        None
    );
}
#[test]
fn assets_filtered_and_fetch_via_mock() {
    let mut r = rel("v3.0.0", false);
    r["assets"] = json!([{"name": "a.zip", "browser_download_url": "https://x/a.zip", "size": 10}, {"name": "", "browser_download_url": "u"}]);
    let s = MockServer::start();
    s.mock(
        "GET",
        "/releases",
        vec![
            MockResponse::json(json!([r])),
            MockResponse::json(json!({"message": "rate limited"})),
        ],
    );
    let c = BiliClient::new(Endpoints::all(s.url()));
    let u = fetch_update(
        &c,
        &format!("{}/releases", s.url()),
        "2.0.0",
        Channel::Stable,
    )
    .unwrap()
    .unwrap();
    assert_eq!(
        u.assets,
        vec![Asset {
            name: "a.zip".into(),
            browser_download_url: "https://x/a.zip".into(),
            size: 10
        }]
    );
    assert_eq!(
        s.requests()[0].header("user-agent"),
        Some("biliTickerBuy/2.0.0")
    );
    assert!(fetch_update(
        &c,
        &format!("{}/releases", s.url()),
        "2.0.0",
        Channel::Stable
    )
    .unwrap_err()
    .contains("无法识别"));
}
