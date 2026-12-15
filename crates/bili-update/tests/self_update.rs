//! Self-update install tests against loopback wiremock release servers.
use bili_http::{BiliClient, Endpoints};
use bili_testkit::{MockResponse, MockServer};
use bili_update::*;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Returns a fresh temporary directory path for a test.
fn test_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("bili-update-{name}"));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// Computes the lowercase hex SHA-256 digest of bytes.
fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::new();
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Builds a `.tar.gz` archive from `(path, bytes)` entries.
fn make_tar_gz(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let encoder = GzEncoder::new(Vec::new(), Compression::default());
    let mut builder = tar::Builder::new(encoder);
    for (path, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, path, data.as_slice())
            .unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap()
}

/// Builds a `.zip` archive from `(path, bytes)` entries.
fn make_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let cursor = std::io::Cursor::new(Vec::new());
    let mut writer = zip::ZipWriter::new(cursor);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for (path, data) in entries {
        writer.start_file(path, options).unwrap();
        writer.write_all(data).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

/// Creates an old package-layout installation with user configs to preserve.
fn make_install(name: &str) -> (PathBuf, InstallLayout) {
    let dir = test_dir(name);
    fs::create_dir_all(dir.join("web/assets")).unwrap();
    fs::create_dir_all(dir.join("configs")).unwrap();
    fs::write(dir.join("btb-server"), "old-server").unwrap();
    fs::write(dir.join("btb"), "old-btb").unwrap();
    fs::write(dir.join("web/index.html"), "old-index").unwrap();
    fs::write(dir.join("web/assets/app.js"), "old-js").unwrap();
    fs::write(dir.join("web/old.css"), "stale").unwrap();
    fs::write(dir.join("start.sh"), "old-start").unwrap();
    fs::write(dir.join("README.md"), "old-readme").unwrap();
    fs::write(dir.join("config.json"), "{\"barkToken\":\"KEEP\"}").unwrap();
    fs::write(dir.join("cookies.json"), "COOKIES").unwrap();
    fs::write(dir.join("tasks.json"), "TASKS").unwrap();
    fs::write(dir.join("configs/task.json"), "CONFIG").unwrap();
    fs::write(dir.join("notes.txt"), "USER").unwrap();
    let layout = detect_layout_in_dir(&dir).unwrap();
    (dir, layout)
}

/// Builds the package entries for a release archive.
fn package_entries(tag: &str, platform: Platform) -> Vec<(String, Vec<u8>)> {
    let root = format!("biliTickerBuy-{tag}-{}", platform.key());
    let server = platform.server_binary();
    let launcher = if platform == Platform::WindowsX86_64 {
        "start.bat"
    } else {
        "start.sh"
    };
    vec![
        (format!("{root}/{server}"), b"new-server".to_vec()),
        (
            format!("{root}/btb{}", server.trim_start_matches("btb-server")),
            b"new-btb".to_vec(),
        ),
        (format!("{root}/web/index.html"), b"new-index".to_vec()),
        (format!("{root}/web/assets/app.js"), b"new-js".to_vec()),
        (format!("{root}/{launcher}"), b"new-start".to_vec()),
        (format!("{root}/README.md"), b"new-readme".to_vec()),
    ]
}

/// Builds a release JSON array with asset and checksum download URLs.
fn release_json(base: &str, tag: &str, asset_name: &str, size: usize) -> Value {
    json!([{
        "tag_name": tag,
        "name": tag,
        "html_url": format!("https://example.test/{tag}"),
        "body": "notes",
        "prerelease": false,
        "draft": false,
        "published_at": "",
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{base}/downloads/asset"),
                "size": size
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": format!("{base}/downloads/SHA256SUMS.txt"),
                "size": 1
            }
        ]
    }])
}

/// Serves a release list, archive, and checksum file from `s`.
fn mock_release(s: &MockServer, tag: &str, platform: Platform, archive: Vec<u8>) -> String {
    let asset_name = platform.asset_name(tag);
    s.mock(
        "GET",
        "/repos/releases",
        vec![MockResponse::json(release_json(
            s.url(),
            tag,
            &asset_name,
            archive.len(),
        ))],
    );
    s.mock(
        "GET",
        "/downloads/asset",
        vec![MockResponse::bytes(
            "application/octet-stream",
            archive.clone(),
        )],
    );
    let sums = format!("{}  {asset_name}\n", sha256_hex(&archive));
    s.mock(
        "GET",
        "/downloads/SHA256SUMS.txt",
        vec![MockResponse::text(200, sums)],
    );
    asset_name
}

/// Asserts the installed files are the new versions and user data is intact.
fn assert_installed_and_preserved(dir: &Path) {
    assert_eq!(
        fs::read_to_string(dir.join("btb-server")).unwrap(),
        "new-server"
    );
    assert_eq!(fs::read_to_string(dir.join("btb")).unwrap(), "new-btb");
    assert_eq!(
        fs::read_to_string(dir.join("web/index.html")).unwrap(),
        "new-index"
    );
    assert_eq!(
        fs::read_to_string(dir.join("web/assets/app.js")).unwrap(),
        "new-js"
    );
    assert!(!dir.join("web/old.css").exists());
    assert_eq!(
        fs::read_to_string(dir.join("start.sh")).unwrap(),
        "new-start"
    );
    assert_eq!(
        fs::read_to_string(dir.join("README.md")).unwrap(),
        "new-readme"
    );
    assert_eq!(
        fs::read_to_string(dir.join("config.json")).unwrap(),
        "{\"barkToken\":\"KEEP\"}"
    );
    assert_eq!(
        fs::read_to_string(dir.join("cookies.json")).unwrap(),
        "COOKIES"
    );
    assert_eq!(fs::read_to_string(dir.join("tasks.json")).unwrap(), "TASKS");
    assert_eq!(
        fs::read_to_string(dir.join("configs/task.json")).unwrap(),
        "CONFIG"
    );
    assert_eq!(fs::read_to_string(dir.join("notes.txt")).unwrap(), "USER");
    let leftovers: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".btb-update-"))
        .collect();
    assert!(leftovers.is_empty(), "update temp dirs left behind");
}

#[test]
fn applies_tar_gz_release_and_preserves_configs() {
    let platform = Platform::current().unwrap();
    if platform == Platform::WindowsX86_64 {
        return;
    }
    let archive = make_tar_gz(&package_entries("v9.0.0", platform));
    let s = MockServer::start();
    mock_release(&s, "v9.0.0", platform, archive);
    let client = BiliClient::new(Endpoints::all(s.url()));
    let release = fetch_update(
        &client,
        &format!("{}/repos/releases", s.url()),
        "0.1.0",
        Channel::Stable,
    )
    .unwrap()
    .unwrap();
    let (dir, layout) = make_install("apply-tar");
    let outcome = apply_release(&layout, &release, platform, "biliTickerBuy/0.1.0").unwrap();
    assert_eq!(outcome.tag_name, "v9.0.0");
    assert_eq!(outcome.version, "9.0.0");
    assert!(outcome.replaced.contains(&"btb-server".to_string()));
    assert_installed_and_preserved(&dir);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(dir.join("btb-server"))
            .unwrap()
            .permissions()
            .mode();
        assert_ne!(mode & 0o111, 0, "server binary must be executable");
    }
}

#[test]
fn applies_zip_release_for_platform_name() {
    let archive = make_zip(&package_entries("v9.0.0", Platform::WindowsX86_64));
    let s = MockServer::start();
    mock_release(&s, "v9.0.0", Platform::WindowsX86_64, archive);
    let client = BiliClient::new(Endpoints::all(s.url()));
    let release = fetch_update(
        &client,
        &format!("{}/repos/releases", s.url()),
        "0.1.0",
        Channel::Stable,
    )
    .unwrap()
    .unwrap();
    let dir = test_dir("apply-zip");
    fs::create_dir_all(dir.join("web")).unwrap();
    fs::write(dir.join("btb-server.exe"), "old-server").unwrap();
    fs::write(dir.join("btb.exe"), "old-btb").unwrap();
    fs::write(dir.join("web/index.html"), "old-index").unwrap();
    fs::write(dir.join("start.bat"), "old-start").unwrap();
    fs::write(dir.join("config.json"), "KEEP").unwrap();
    let layout = detect_layout_in_dir(&dir).unwrap();
    let outcome = apply_release(
        &layout,
        &release,
        Platform::WindowsX86_64,
        "biliTickerBuy/0.1.0",
    )
    .unwrap();
    assert!(outcome.replaced.contains(&"btb-server.exe".to_string()));
    assert_eq!(
        fs::read_to_string(dir.join("btb-server.exe")).unwrap(),
        "new-server"
    );
    assert_eq!(
        fs::read_to_string(dir.join("web/index.html")).unwrap(),
        "new-index"
    );
    assert_eq!(
        fs::read_to_string(dir.join("start.bat")).unwrap(),
        "new-start"
    );
    assert_eq!(fs::read_to_string(dir.join("config.json")).unwrap(), "KEEP");
}

#[test]
fn rejects_bad_checksum_without_touching_install() {
    let platform = Platform::current().unwrap();
    if platform == Platform::WindowsX86_64 {
        return;
    }
    let archive = make_tar_gz(&package_entries("v9.0.0", platform));
    let asset_name = platform.asset_name("v9.0.0");
    let s = MockServer::start();
    s.mock(
        "GET",
        "/repos/releases",
        vec![MockResponse::json(release_json(
            s.url(),
            "v9.0.0",
            &asset_name,
            archive.len(),
        ))],
    );
    s.mock(
        "GET",
        "/downloads/asset",
        vec![MockResponse::bytes("application/octet-stream", archive)],
    );
    s.mock(
        "GET",
        "/downloads/SHA256SUMS.txt",
        vec![MockResponse::text(
            200,
            format!("{}  {asset_name}\n", "0".repeat(64)),
        )],
    );
    let client = BiliClient::new(Endpoints::all(s.url()));
    let release = fetch_update(
        &client,
        &format!("{}/repos/releases", s.url()),
        "0.1.0",
        Channel::Stable,
    )
    .unwrap()
    .unwrap();
    let (dir, layout) = make_install("bad-checksum");
    let err = apply_release(&layout, &release, platform, "biliTickerBuy/0.1.0").unwrap_err();
    assert!(err.contains("校验失败"), "{err}");
    assert_eq!(
        fs::read_to_string(dir.join("btb-server")).unwrap(),
        "old-server"
    );
    assert_eq!(
        fs::read_to_string(dir.join("web/index.html")).unwrap(),
        "old-index"
    );
    assert_eq!(
        fs::read_to_string(dir.join("config.json")).unwrap(),
        "{\"barkToken\":\"KEEP\"}"
    );
    let leftovers = fs::read_dir(&dir)
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with(".btb-update-"));
    assert_eq!(leftovers.count(), 0);
}

#[test]
fn detects_supported_layouts_and_rejects_dev_runs() {
    let dir = test_dir("layouts");
    fs::create_dir_all(dir.join("web")).unwrap();
    fs::write(dir.join("web/index.html"), "web").unwrap();
    fs::write(dir.join("btb-server"), "bin").unwrap();
    assert!(detect_layout_in_dir(&dir).is_err());

    fs::write(dir.join("start.sh"), "#!/bin/sh").unwrap();
    let layout = detect_layout_in_dir(&dir).unwrap();
    assert_eq!(layout.kind, InstallKind::Package);

    let bundle = test_dir("layouts-app").join("biliTickerBuy.app");
    let resources = bundle.join("Contents/Resources");
    fs::create_dir_all(resources.join("web")).unwrap();
    fs::write(bundle.join("Contents/Info.plist"), "plist").unwrap();
    fs::write(resources.join("app-launcher.sh"), "#!/bin/bash").unwrap();
    fs::write(resources.join("web/index.html"), "web").unwrap();
    fs::write(resources.join("btb-server"), "bin").unwrap();
    let layout = detect_layout_in_dir(&resources).unwrap();
    assert_eq!(layout.kind, InstallKind::MacApp);
    assert_eq!(layout.app_bundle, Some(bundle));
}

#[test]
fn parses_sha256sums_lines_and_platform_assets() {
    let digest = sha256_hex(b"hello");
    let text = format!("# comment\n{digest} *pkg.tar.gz\n");
    assert_eq!(parse_sha256sums(&text, "pkg.tar.gz").unwrap(), digest);
    assert!(parse_sha256sums(&text, "other.tar.gz").is_err());
    assert_eq!(
        Platform::LinuxX86_64.asset_name("v1.2.3"),
        "biliTickerBuy-v1.2.3-linux-x86_64.tar.gz"
    );
    assert_eq!(
        Platform::WindowsX86_64.asset_name("v1.2.3"),
        "biliTickerBuy-v1.2.3-windows-x86_64.zip"
    );

    let release = ReleaseInfo {
        version: "1.0.0".into(),
        tag_name: "v1.0.0".into(),
        name: "v1.0.0".into(),
        html_url: String::new(),
        body: String::new(),
        prerelease: false,
        published_at: String::new(),
        assets: vec![
            Asset {
                name: "biliTickerBuy-v1.0.0-macos-aarch64.tar.gz".into(),
                browser_download_url: "https://example.test/a".into(),
                size: 1,
            },
            Asset {
                name: "SHA256SUMS.txt".into(),
                browser_download_url: "https://example.test/s".into(),
                size: 1,
            },
        ],
    };
    assert!(select_platform_asset(&release, Platform::WindowsX86_64).is_err());
    assert_eq!(
        select_platform_asset(&release, Platform::MacosAarch64)
            .unwrap()
            .browser_download_url,
        "https://example.test/a"
    );
}
