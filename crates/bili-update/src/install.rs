//! Local self-update installation: download the matching release archive,
//! verify its SHA-256 checksum, extract it, and replace only the packaged
//! application files so user data/config files stay untouched.
use crate::{Asset, ReleaseInfo};
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Name of the checksum asset published alongside every release.
pub const CHECKSUM_ASSET: &str = "SHA256SUMS.txt";

/// Files and directories owned by the release package; user data files are
/// deliberately absent so updating never removes or overwrites configuration.
const MANAGED_ITEMS: &[&str] = &[
    "btb-server",
    "btb-server.exe",
    "btb",
    "btb.exe",
    "web",
    "start.sh",
    "start.bat",
    "README.md",
    "LICENSE",
];

/// Supported release package platforms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    LinuxX86_64,
    LinuxAarch64,
    MacosAarch64,
    MacosX86_64,
    WindowsX86_64,
}

impl Platform {
    /// Detects the compile-time platform as a release package platform key.
    pub fn current() -> Result<Self, String> {
        match (std::env::consts::OS, std::env::consts::ARCH) {
            ("linux", "x86_64") => Ok(Self::LinuxX86_64),
            ("linux", "aarch64") => Ok(Self::LinuxAarch64),
            ("macos", "aarch64") => Ok(Self::MacosAarch64),
            ("macos", "x86_64") => Ok(Self::MacosX86_64),
            ("windows", "x86_64") => Ok(Self::WindowsX86_64),
            (os, arch) => Err(format!("当前平台（{os}/{arch}）暂不支持自动更新。")),
        }
    }

    /// Returns the platform suffix used in release asset file names.
    pub fn key(self) -> &'static str {
        match self {
            Self::LinuxX86_64 => "linux-x86_64",
            Self::LinuxAarch64 => "linux-aarch64",
            Self::MacosAarch64 => "macos-aarch64",
            Self::MacosX86_64 => "macos-x86_64",
            Self::WindowsX86_64 => "windows-x86_64",
        }
    }

    /// Returns the archive extension without a leading dot.
    pub fn archive_ext(self) -> &'static str {
        match self {
            Self::WindowsX86_64 => "zip",
            _ => "tar.gz",
        }
    }

    /// Returns the exact release asset name for a release tag.
    pub fn asset_name(self, tag: &str) -> String {
        format!("biliTickerBuy-{tag}-{}.{}", self.key(), self.archive_ext())
    }

    /// Returns the server executable file name inside the package.
    pub fn server_binary(self) -> &'static str {
        match self {
            Self::WindowsX86_64 => "btb-server.exe",
            _ => "btb-server",
        }
    }
}

/// How the currently running server was installed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallKind {
    Package,
    MacApp,
}

/// Resolved installation layout used to replace files and relaunch the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstallLayout {
    /// Directory containing the server binary and bundled `web/` directory.
    pub install_dir: PathBuf,
    /// Path of the installed server executable.
    pub exe_path: PathBuf,
    /// Installation flavour.
    pub kind: InstallKind,
    /// Enclosing `.app` bundle on macOS app installs.
    pub app_bundle: Option<PathBuf>,
}

/// Result details after a successful replacement of application files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplyOutcome {
    pub version: String,
    pub tag_name: String,
    pub replaced: Vec<String>,
}

/// Selects the release asset matching `platform` and the release tag.
pub fn select_platform_asset<'a>(
    release: &'a ReleaseInfo,
    platform: Platform,
) -> Result<&'a Asset, String> {
    let expected = platform.asset_name(&release.tag_name);
    if let Some(asset) = release.assets.iter().find(|a| a.name == expected) {
        return Ok(asset);
    }
    let suffix = format!("-{}.{}", platform.key(), platform.archive_ext());
    release
        .assets
        .iter()
        .find(|a| a.name.starts_with("biliTickerBuy-") && a.name.ends_with(&suffix))
        .ok_or_else(|| {
            format!(
                "发布 {} 中未找到当前平台（{}）的安装包 {expected}。",
                release.tag_name,
                platform.key()
            )
        })
}

/// Selects the SHA-256 checksum file published with a release.
fn select_checksum_asset(release: &ReleaseInfo) -> Result<&Asset, String> {
    release
        .assets
        .iter()
        .find(|a| a.name == CHECKSUM_ASSET)
        .ok_or_else(|| {
            format!(
                "发布 {} 缺少校验文件 {CHECKSUM_ASSET}，已中止更新。",
                release.tag_name
            )
        })
}

/// Finds the enclosing `.app` bundle containing an installed resources directory.
fn find_app_bundle(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|p| {
            p.extension().and_then(|e| e.to_str()) == Some("app")
                && p.join("Contents").join("Info.plist").is_file()
        })
        .map(Path::to_path_buf)
}

/// Detects the installation layout from a running executable path.
pub fn detect_layout_for_exe(exe: &Path) -> Result<InstallLayout, String> {
    let dir = exe
        .parent()
        .ok_or_else(|| "无法确定程序安装目录。".to_string())?;
    detect_layout_in_dir(dir)
}

/// Detects a supported self-update layout for an installation directory.
pub fn detect_layout_in_dir(dir: &Path) -> Result<InstallLayout, String> {
    let has_web = dir.join("web").join("index.html").is_file();
    let server_name = if cfg!(windows) {
        "btb-server.exe"
    } else {
        "btb-server"
    };
    let exe_path = dir.join(server_name);
    if has_web && (dir.join("start.sh").is_file() || dir.join("start.bat").is_file()) {
        return Ok(InstallLayout {
            install_dir: dir.to_path_buf(),
            exe_path,
            kind: InstallKind::Package,
            app_bundle: None,
        });
    }
    if has_web && dir.join("app-launcher.sh").is_file() {
        if let Some(bundle) = find_app_bundle(dir) {
            let exe = if dir.join("btb-server").is_file() {
                dir.join("btb-server")
            } else {
                exe_path
            };
            return Ok(InstallLayout {
                install_dir: dir.to_path_buf(),
                exe_path: exe,
                kind: InstallKind::MacApp,
                app_bundle: Some(bundle),
            });
        }
    }
    Err("当前运行方式不支持自动更新。自动更新仅支持通过安装脚本或发布压缩包安装的本地版本；Docker 或源码运行请手动更新。".into())
}

/// Parses `SHA256SUMS.txt` text and returns the lowercase digest for `filename`.
pub fn parse_sha256sums(text: &str, filename: &str) -> Result<String, String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        let name = name.trim_start_matches('*');
        let matches = name == filename
            || Path::new(name).file_name().and_then(|n| n.to_str()) == Some(filename);
        if matches && hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ok(hash.to_ascii_lowercase());
        }
    }
    Err(format!("校验文件中未找到 {filename} 的 SHA-256 记录。"))
}

/// Computes the lowercase hex SHA-256 digest of a file.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut file =
        File::open(path).map_err(|e| format!("无法读取安装包 {}：{e}", path.display()))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| format!("读取安装包 {} 失败：{e}", path.display()))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

/// Verifies a downloaded archive against a checksum file entry.
fn verify_checksum(archive: &Path, checksum_text: &str, filename: &str) -> Result<(), String> {
    let expected = parse_sha256sums(checksum_text, filename)?;
    let actual = sha256_file(archive)?;
    if actual != expected {
        return Err(format!(
            "安装包校验失败：期望 SHA-256 {expected}，实际 {actual}。已中止更新。"
        ));
    }
    Ok(())
}

/// Builds a short-timeout HTTP agent for release metadata and downloads.
fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .redirects(10)
        .build()
}

/// Converts a `ureq` failure into a user-facing Chinese error message.
fn map_ureq_error(error: ureq::Error, context: &str) -> String {
    match error {
        ureq::Error::Status(code, _) => format!("{context}（HTTP {code}）"),
        ureq::Error::Transport(transport) => format!("{context}：{transport}"),
    }
}

/// Downloads a URL into memory as UTF-8 text.
fn download_text(url: &str, user_agent: &str) -> Result<String, String> {
    let agent = build_agent();
    let response = agent
        .get(url)
        .set("user-agent", user_agent)
        .call()
        .map_err(|e| map_ureq_error(e, "下载校验文件失败"))?;
    response
        .into_string()
        .map_err(|e| format!("读取校验文件失败：{e}"))
}

/// Streams a URL to a local file.
fn download_file(url: &str, dest: &Path, user_agent: &str) -> Result<(), String> {
    let agent = build_agent();
    let response = agent
        .get(url)
        .set("user-agent", user_agent)
        .call()
        .map_err(|e| map_ureq_error(e, "下载安装包失败"))?;
    let mut reader = response.into_reader();
    let mut file = File::create(dest).map_err(|e| format!("无法创建临时安装包文件：{e}"))?;
    io::copy(&mut reader, &mut file).map_err(|e| format!("下载安装包失败：{e}"))?;
    file.flush()
        .map_err(|e| format!("写入临时安装包失败：{e}"))?;
    Ok(())
}

/// Supported archive container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArchiveFormat {
    TarGz,
    Zip,
}

/// Resolves the archive format from the release asset name.
fn archive_format(asset_name: &str) -> Result<ArchiveFormat, String> {
    if asset_name.ends_with(".tar.gz") {
        Ok(ArchiveFormat::TarGz)
    } else if asset_name.ends_with(".zip") {
        Ok(ArchiveFormat::Zip)
    } else {
        Err(format!("不支持的安装包格式：{asset_name}"))
    }
}

/// Rejects archive entry paths that are absolute or contain parent traversal.
fn validate_relative_path(path: &Path) -> Result<(), String> {
    let safe = !path.as_os_str().is_empty()
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !safe {
        return Err(format!("安装包包含不安全的路径：{}", path.display()));
    }
    Ok(())
}

/// Extracts a `.tar.gz` or `.zip` archive into `dest` with path traversal checks.
fn extract_archive(archive: &Path, dest: &Path, format: ArchiveFormat) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("无法创建解压目录 {}：{e}", dest.display()))?;
    match format {
        ArchiveFormat::TarGz => extract_tar_gz(archive, dest),
        ArchiveFormat::Zip => extract_zip(archive, dest),
    }
}

/// Extracts a gzip-compressed tar archive while rejecting links and unsafe paths.
fn extract_tar_gz(archive: &Path, dest: &Path) -> Result<(), String> {
    let file =
        File::open(archive).map_err(|e| format!("无法打开安装包 {}：{e}", archive.display()))?;
    let decoder = GzDecoder::new(BufReader::new(file));
    let mut tar = tar::Archive::new(decoder);
    let entries = tar
        .entries()
        .map_err(|e| format!("读取安装包目录失败：{e}"))?;
    for entry in entries {
        let mut entry = entry.map_err(|e| format!("读取安装包条目失败：{e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("读取安装包路径失败：{e}"))?
            .into_owned();
        validate_relative_path(&path)?;
        let kind = entry.header().entry_type();
        if kind.is_symlink() || kind.is_hard_link() {
            return Err(format!("安装包包含不支持的链接文件：{}", path.display()));
        }
        let unpacked = entry
            .unpack_in(dest)
            .map_err(|e| format!("解压安装包失败：{e}"))?;
        if !unpacked {
            return Err(format!("拒绝解压不安全的安装包路径：{}", path.display()));
        }
    }
    Ok(())
}

/// Extracts a zip archive while rejecting unsafe paths and preserving unix modes.
fn extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let file =
        File::open(archive).map_err(|e| format!("无法打开安装包 {}：{e}", archive.display()))?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| format!("解压安装包失败：{e}"))?;
    for index in 0..zip.len() {
        let mut item = zip
            .by_index(index)
            .map_err(|e| format!("读取安装包条目失败：{e}"))?;
        let Some(relative) = item.enclosed_name() else {
            return Err("安装包包含不安全的路径。".to_string());
        };
        validate_relative_path(&relative)?;
        let out = dest.join(&relative);
        if item.is_dir() {
            fs::create_dir_all(&out)
                .map_err(|e| format!("创建目录 {} 失败：{e}", out.display()))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录 {} 失败：{e}", parent.display()))?;
        }
        let mut output =
            File::create(&out).map_err(|e| format!("写入文件 {} 失败：{e}", out.display()))?;
        io::copy(&mut item, &mut output).map_err(|e| format!("解压安装包失败：{e}"))?;
        #[cfg(unix)]
        if let Some(mode) = item.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&out, fs::Permissions::from_mode(mode & 0o777))
                .map_err(|e| format!("设置文件权限 {} 失败：{e}", out.display()))?;
        }
    }
    Ok(())
}

/// Finds the directory inside the extracted archive that holds the package files.
fn find_package_root(extract_dir: &Path, platform: Platform) -> Result<PathBuf, String> {
    let server = platform.server_binary();
    let mut candidates = vec![extract_dir.to_path_buf()];
    if let Ok(entries) = fs::read_dir(extract_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                candidates.push(path.clone());
                if let Ok(children) = fs::read_dir(&path) {
                    for child in children.flatten() {
                        if child.path().is_dir() {
                            candidates.push(child.path());
                        }
                    }
                }
            }
        }
    }
    candidates
        .into_iter()
        .find(|dir| dir.join(server).is_file() && dir.join("web").join("index.html").is_file())
        .ok_or_else(|| format!("安装包内容不符合预期：缺少 {server} 或 web/index.html。"))
}

/// Recursively copies a directory from the extracted package into the stage directory.
fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("创建目录 {} 失败：{e}", dst.display()))?;
    let entries = fs::read_dir(src).map_err(|e| format!("读取目录 {} 失败：{e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("读取目录条目失败：{e}"))?;
        let file_type = entry
            .file_type()
            .map_err(|e| format!("读取文件类型失败：{e}"))?;
        if file_type.is_symlink() {
            return Err(format!(
                "安装包包含不支持的链接文件：{}",
                entry.path().display()
            ));
        }
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&from, &to)?;
        } else if file_type.is_file() {
            fs::copy(&from, &to).map_err(|e| format!("复制文件 {} 失败：{e}", from.display()))?;
        }
    }
    Ok(())
}

/// Stages only the packaged application files and restores executable modes.
fn stage_package(package_root: &Path, new_dir: &Path, platform: Platform) -> Result<(), String> {
    fs::create_dir_all(new_dir)
        .map_err(|e| format!("创建暂存目录 {} 失败：{e}", new_dir.display()))?;
    for &name in MANAGED_ITEMS {
        let src = package_root.join(name);
        if src.symlink_metadata().is_err() {
            continue;
        }
        let dst = new_dir.join(name);
        if src.is_dir() {
            copy_dir_all(&src, &dst)?;
        } else {
            fs::copy(&src, &dst).map_err(|e| format!("复制文件 {} 失败：{e}", src.display()))?;
        }
    }
    if !new_dir.join(platform.server_binary()).is_file()
        || !new_dir.join("web").join("index.html").is_file()
    {
        return Err("安装包缺少 btb-server 或 web/index.html，已中止更新。".to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for name in [platform.server_binary(), "btb", "start.sh"] {
            let path = new_dir.join(name);
            if path.is_file() {
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755))
                    .map_err(|e| format!("设置可执行权限 {} 失败：{e}", path.display()))?;
            }
        }
    }
    Ok(())
}

/// Removes a replaced path when rolling back a failed swap.
fn remove_any(path: &Path) {
    if path.is_dir() {
        let _ = fs::remove_dir_all(path);
    } else {
        let _ = fs::remove_file(path);
    }
}

/// Records a performed replacement so a later failure can restore old files.
struct SwapEntry {
    dst: PathBuf,
    backup: PathBuf,
    had_old: bool,
}

/// Restores all previously swapped files from their backups in reverse order.
fn rollback_swaps(done: &[SwapEntry]) {
    for entry in done.iter().rev() {
        remove_any(&entry.dst);
        if entry.had_old {
            let _ = fs::rename(&entry.backup, &entry.dst);
        }
    }
}

/// Re-signs a macOS app bundle after its bundled binaries were replaced.
fn sign_app_bundle(bundle: &Path) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let status = std::process::Command::new("codesign")
            .args(["--force", "--deep", "--sign", "-"])
            .arg(bundle)
            .status()
            .map_err(|e| format!("无法执行 codesign：{e}"))?;
        if !status.success() {
            return Err(format!("codesign 退出失败（{status}）"));
        }
        Ok(())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = bundle;
        Ok(())
    }
}

/// Moves new files into the installation directory, keeping rollback backups.
fn swap_in(
    layout: &InstallLayout,
    new_dir: &Path,
    backup_dir: &Path,
) -> Result<Vec<String>, String> {
    fs::create_dir_all(backup_dir).map_err(|e| format!("创建备份目录失败：{e}"))?;
    let mut names: Vec<String> = fs::read_dir(new_dir)
        .map_err(|e| format!("读取暂存目录失败：{e}"))?
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    let mut done: Vec<SwapEntry> = Vec::new();
    for name in &names {
        let src = new_dir.join(name);
        let dst = layout.install_dir.join(name);
        let backup = backup_dir.join(name);
        let had_old = dst.symlink_metadata().is_ok();
        if had_old {
            if let Err(error) = fs::rename(&dst, &backup) {
                rollback_swaps(&done);
                return Err(format!("替换 {} 失败：{error}", dst.display()));
            }
        }
        if let Err(error) = fs::rename(&src, &dst) {
            if had_old {
                let _ = fs::rename(&backup, &dst);
            }
            rollback_swaps(&done);
            return Err(format!("写入 {} 失败：{error}", dst.display()));
        }
        done.push(SwapEntry {
            dst,
            backup,
            had_old,
        });
    }
    if let Some(bundle) = &layout.app_bundle {
        if let Err(error) = sign_app_bundle(bundle) {
            rollback_swaps(&done);
            let _ = sign_app_bundle(bundle);
            return Err(format!("更新后的应用重新签名失败：{error}"));
        }
    }
    Ok(names)
}

/// Temporary directory inside the installation directory that is cleaned on drop.
struct WorkDir(PathBuf);

impl Drop for WorkDir {
    /// Best-effort removes the temporary update workspace.
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Creates a unique writable temporary directory beside the installed files.
fn create_work_dir(install_dir: &Path) -> Result<WorkDir, String> {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = install_dir.join(format!(".btb-update-{}-{nanos}", std::process::id()));
    fs::create_dir(&dir).map_err(|e| {
        format!(
            "无法写入安装目录 {}（{e}）。请检查目录权限。",
            install_dir.display()
        )
    })?;
    Ok(WorkDir(dir))
}

/// Downloads, verifies, extracts, and installs `release` over `layout`.
pub fn apply_release(
    layout: &InstallLayout,
    release: &ReleaseInfo,
    platform: Platform,
    user_agent: &str,
) -> Result<ApplyOutcome, String> {
    let asset = select_platform_asset(release, platform)?;
    let checksum_asset = select_checksum_asset(release)?;
    let format = archive_format(&asset.name)?;
    let work = create_work_dir(&layout.install_dir)?;
    let archive = work.0.join("download.archive");
    download_file(&asset.browser_download_url, &archive, user_agent)?;
    if asset.size > 0 {
        let actual = fs::metadata(&archive).map(|m| m.len()).unwrap_or(0);
        if actual != asset.size {
            return Err(format!(
                "安装包大小不符：期望 {} 字节，实际 {actual} 字节。已中止更新。",
                asset.size
            ));
        }
    }
    let checksum_text = download_text(&checksum_asset.browser_download_url, user_agent)?;
    verify_checksum(&archive, &checksum_text, &asset.name)?;
    let extract_dir = work.0.join("extract");
    extract_archive(&archive, &extract_dir, format)?;
    let package_root = find_package_root(&extract_dir, platform)?;
    let new_dir = work.0.join("new");
    stage_package(&package_root, &new_dir, platform)?;
    let backup_dir = work.0.join("old");
    let replaced = swap_in(layout, &new_dir, &backup_dir)?;
    Ok(ApplyOutcome {
        version: release.version.clone(),
        tag_name: release.tag_name.clone(),
        replaced,
    })
}
