//! CLI / 服务端自更新子命令（`melo update [--check] [--version <tag>] [--mirror <prefix>]`）。
//!
//! 安全边界：
//! - 从 GitHub Releases 拉取目标平台压缩包与 `SHA256SUMS.txt`，强制校验 SHA-256 一致后才执行原子替换；
//! - 同时更新同目录下的 `melo` 与 `melo-mcp`（若压缩包内包含）；
//! - 仅输出清晰的重启提示（如 `systemctl --user restart melo`），绝不擅自强杀外部托管的常驻服务。

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::cli::output::emit_success;
use crate::core::error::{MeloError, MeloResult};

#[cfg(test)]
mod tests;

/// 默认 GitHub 仓库坐标（可用 `MELO_REPO` 覆盖）。
pub const DEFAULT_RELEASE_REPO: &str = "mudssky/melo";

/// `melo update` 的结构化输出结果（兼容 `--format json` 与人类可读输出）。
#[derive(Debug, Clone, Serialize)]
pub struct UpdateCommandReport {
    /// 当前运行版本。
    pub current_version: String,
    /// 目标发布版本（无前导 `v`）。
    pub target_version: String,
    /// 是否存在比当前版本更新的版本。
    pub update_available: bool,
    /// 本次是否实际执行了替换安装（`--check` 或已为同版本时为 `false`）。
    pub updated: bool,
    /// 替换后的可执行文件路径列表。
    pub installed_binaries: Vec<String>,
    /// 重启指引（绝不自动强杀外部托管的 daemon）。
    pub restart_hint: String,
}

/// 执行 `melo update` 子命令。
///
/// # 参数
/// - `check_only`：仅检查是否有新版本，不下载替换
/// - `version`：可选指定目标版本号或 tag（如 `2.0.1` 或 `v2.0.1`）
/// - `mirror`：可选下载镜像/代理前缀（如 `https://gh-proxy.org/`）
///
/// # 返回值
/// - `MeloResult<()>`：检查或更新成功返回 `Ok(())`
pub async fn run_update(
    check_only: bool,
    version: Option<&str>,
    mirror: Option<&str>,
) -> MeloResult<()> {
    let repo = std::env::var("MELO_REPO")
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| DEFAULT_RELEASE_REPO.to_string());
    let mirror_prefix = mirror
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .or_else(|| {
            std::env::var("MELO_UPDATE_MIRROR")
                .ok()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        });

    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let client = reqwest::Client::builder()
        .user_agent(format!("melo-cli/{current_version}"))
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|err| MeloError::Message(format!("build_http_client_failed: {err}")))?;

    let target_tag = match version.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => normalize_tag(v),
        None => fetch_latest_tag(&client, &repo).await?,
    };
    let target_version = target_tag.trim_start_matches('v').to_string();
    let update_available = is_newer_version(&current_version, &target_version);

    if check_only || (!update_available && version.is_none()) {
        let report = UpdateCommandReport {
            current_version,
            target_version,
            update_available,
            updated: false,
            installed_binaries: Vec::new(),
            restart_hint: platform_restart_hint().to_string(),
        };
        emit_success(&report)?;
        return Ok(());
    }

    let asset = current_platform_asset(&target_tag)?;
    let base_download = format!("https://github.com/{repo}/releases/download/{target_tag}");
    let archive_url = apply_mirror(
        &format!("{base_download}/{asset}"),
        mirror_prefix.as_deref(),
    );
    let sums_url = apply_mirror(
        &format!("{base_download}/SHA256SUMS.txt"),
        mirror_prefix.as_deref(),
    );

    let sums_text = client
        .get(&sums_url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("fetch_sha256sums_failed: {err}")))?
        .error_for_status()
        .map_err(|err| MeloError::Message(format!("fetch_sha256sums_status: {err}")))?
        .text()
        .await
        .map_err(|err| MeloError::Message(format!("read_sha256sums_failed: {err}")))?;
    let expected_sha = parse_checksum_for_asset(&sums_text, &asset)
        .ok_or_else(|| MeloError::Message(format!("checksum_not_found_in_sha256sums: {asset}")))?;

    let archive_bytes = client
        .get(&archive_url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("download_release_failed: {err}")))?
        .error_for_status()
        .map_err(|err| MeloError::Message(format!("download_release_status: {err}")))?
        .bytes()
        .await
        .map_err(|err| MeloError::Message(format!("read_release_bytes_failed: {err}")))?;

    let actual_sha = sha256_hex(&archive_bytes);
    if !actual_sha.eq_ignore_ascii_case(&expected_sha) {
        return Err(MeloError::Message(format!(
            "sha256_mismatch: expected={expected_sha} actual={actual_sha}"
        )));
    }

    let tmp_dir = tempfile::TempDir::new()
        .map_err(|err| MeloError::Message(format!("create_temp_dir_failed: {err}")))?;
    let archive_path = tmp_dir.path().join(&asset);
    fs::write(&archive_path, &archive_bytes)
        .map_err(|err| MeloError::Message(format!("write_archive_failed: {err}")))?;

    let extract_dir = tmp_dir.path().join("extract");
    fs::create_dir_all(&extract_dir)
        .map_err(|err| MeloError::Message(format!("create_extract_dir_failed: {err}")))?;
    extract_archive(&archive_path, &extract_dir)?;

    let current_exe = std::env::current_exe()
        .map_err(|err| MeloError::Message(format!("resolve_current_exe_failed: {err}")))?;
    let install_dir = current_exe
        .parent()
        .ok_or_else(|| MeloError::Message("resolve_install_dir_failed".to_string()))?;

    let mut installed = Vec::new();
    let bin_names = if cfg!(target_os = "windows") {
        ["melo.exe", "melo-mcp.exe"]
    } else {
        ["melo", "melo-mcp"]
    };

    for bin_name in bin_names {
        let candidate = extract_dir.join(bin_name);
        if candidate.is_file() {
            let dest = install_dir.join(bin_name);
            replace_binary_atomically(&candidate, &dest)?;
            installed.push(dest.to_string_lossy().into_owned());
        }
    }

    if installed.is_empty() {
        return Err(MeloError::Message(
            "release_archive_missing_melo_binary".to_string(),
        ));
    }

    let report = UpdateCommandReport {
        current_version,
        target_version,
        update_available,
        updated: true,
        installed_binaries: installed,
        restart_hint: platform_restart_hint().to_string(),
    };
    emit_success(&report)?;
    Ok(())
}

/// 规范化发布 Tag（确保带前导 `v`）。
///
/// # 参数
/// - `raw`：原始版本或 Tag
///
/// # 返回值
/// - `String`：形如 `v2.0.1` 的规范 Tag
pub fn normalize_tag(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('v') || trimmed.starts_with('V') {
        format!("v{}", &trimmed[1..])
    } else {
        format!("v{trimmed}")
    }
}

/// 判断候选语义化版本号是否严格高于当前版本。
///
/// # 参数
/// - `current`：当前版本（如 `2.0.0`）
/// - `candidate`：目标版本（如 `2.0.1`）
///
/// # 返回值
/// - `bool`：候选版本更新时返回 `true`
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let parse = |s: &str| -> Option<(u64, u64, u64)> {
        let core = s.trim().trim_start_matches('v').split('-').next()?;
        let mut parts = core.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        Some((major, minor, patch))
    };
    match (parse(current), parse(candidate)) {
        (Some(cur), Some(cand)) => cand > cur,
        _ => candidate.trim().trim_start_matches('v') != current.trim().trim_start_matches('v'),
    }
}

/// 按可选镜像前缀重写下载 URL（支持 `https://gh-proxy.org/` 这类前缀代理）。
///
/// # 参数
/// - `url`：原始 GitHub Release URL
/// - `mirror`：可选镜像前缀
///
/// # 返回值
/// - `String`：最终下载 URL
pub fn apply_mirror(url: &str, mirror: Option<&str>) -> String {
    match mirror.map(str::trim).filter(|m| !m.is_empty()) {
        Some(prefix) => format!("{}/{url}", prefix.trim_end_matches('/')),
        None => url.to_string(),
    }
}

/// 根据目标操作系统与架构生成约定的 CLI 发布压缩包名。
///
/// # 参数
/// - `tag`：带 `v` 前缀的发布 Tag
/// - `os`：目标 OS（`linux` / `macos` / `windows`）
/// - `arch`：目标架构（`x86_64` / `aarch64`）
///
/// # 返回值
/// - `MeloResult<String>`：压缩包文件名
pub fn platform_asset_name(tag: &str, os: &str, arch: &str) -> MeloResult<String> {
    let tag = normalize_tag(tag);
    match (os, arch) {
        ("linux", "x86_64") => Ok(format!("melo-{tag}-linux-amd64.tar.gz")),
        ("linux", "aarch64") => Ok(format!("melo-{tag}-linux-arm64.tar.gz")),
        ("macos", "aarch64") => Ok(format!("melo-{tag}-darwin-arm64.tar.gz")),
        ("windows", "x86_64") => Ok(format!("melo-{tag}-windows-amd64.zip")),
        _ => Err(MeloError::Message(format!(
            "unsupported_update_platform: os={os} arch={arch}"
        ))),
    }
}

fn current_platform_asset(tag: &str) -> MeloResult<String> {
    platform_asset_name(tag, std::env::consts::OS, std::env::consts::ARCH)
}

/// 从 `SHA256SUMS.txt` 解析指定制品的 SHA-256 十六进制摘要。
///
/// # 参数
/// - `sums_text`：`SHA256SUMS.txt` 全文
/// - `asset_name`：目标制品文件名
///
/// # 返回值
/// - `Option<String>`：命中时返回 64 位小写十六进制哈希
pub fn parse_checksum_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        let mut parts = trimmed.split_whitespace();
        let Some(hash) = parts.next() else {
            continue;
        };
        let Some(file_col) = parts.next() else {
            continue;
        };
        let clean_name = file_col.trim_start_matches('*');
        let base_name = Path::new(clean_name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(clean_name);
        if base_name == asset_name
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

/// 计算字节切片的 SHA-256 小写十六进制摘要。
///
/// # 参数
/// - `bytes`：输入字节切片
///
/// # 返回值
/// - `String`：64 位小写十六进制摘要
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// 以原子方式替换目标可执行文件（Unix 保留可执行权限并 rename；Windows 兼容运行中 `.exe` 改名替换）。
///
/// # 参数
/// - `src`：解压得到的新二进制路径
/// - `dest`：目标安装路径
///
/// # 返回值
/// - `MeloResult<()>`：替换成功返回 `Ok(())`
pub fn replace_binary_atomically(src: &Path, dest: &Path) -> MeloResult<()> {
    let parent = dest
        .parent()
        .ok_or_else(|| MeloError::Message("invalid_dest_parent".to_string()))?;
    fs::create_dir_all(parent)
        .map_err(|err| MeloError::Message(format!("create_install_dir_failed: {err}")))?;

    let staged = dest.with_extension("new");
    fs::copy(src, &staged)
        .map_err(|err| MeloError::Message(format!("stage_new_binary_failed: {err}")))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = fs::metadata(&staged)
            .map_err(|err| MeloError::Message(format!("stat_staged_failed: {err}")))?
            .permissions();
        perms.set_mode(0o755);
        fs::set_permissions(&staged, perms)
            .map_err(|err| MeloError::Message(format!("chmod_staged_failed: {err}")))?;
        fs::rename(&staged, dest)
            .map_err(|err| MeloError::Message(format!("atomic_replace_failed: {err}")))?;
    }

    #[cfg(windows)]
    {
        let backup = dest.with_extension("old");
        let _ = fs::remove_file(&backup);
        if dest.exists() {
            fs::rename(dest, &backup)
                .map_err(|err| MeloError::Message(format!("backup_running_exe_failed: {err}")))?;
        }
        if let Err(err) = fs::rename(&staged, dest) {
            let _ = fs::rename(&backup, dest);
            return Err(MeloError::Message(format!("replace_exe_failed: {err}")));
        }
        let _ = fs::remove_file(&backup);
    }

    Ok(())
}

async fn fetch_latest_tag(client: &reqwest::Client, repo: &str) -> MeloResult<String> {
    let url = format!("https://api.github.com/repos/{repo}/releases/latest");
    let body: serde_json::Value = client
        .get(&url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("fetch_latest_release_failed: {err}")))?
        .error_for_status()
        .map_err(|err| MeloError::Message(format!("fetch_latest_release_status: {err}")))?
        .json()
        .await
        .map_err(|err| MeloError::Message(format!("decode_latest_release_failed: {err}")))?;
    let tag = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| MeloError::Message("latest_release_missing_tag_name".to_string()))?;
    Ok(normalize_tag(tag))
}

fn extract_archive(archive_path: &Path, extract_dir: &Path) -> MeloResult<()> {
    let ext = archive_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    let status = if ext.eq_ignore_ascii_case("zip") {
        let script = format!(
            "Expand-Archive -Path '{}' -DestinationPath '{}' -Force",
            archive_path.display(),
            extract_dir.display()
        );
        Command::new("pwsh")
            .args(["-NoProfile", "-Command", &script])
            .status()
            .or_else(|_| {
                Command::new("powershell")
                    .args(["-NoProfile", "-Command", &script])
                    .status()
            })
            .map_err(|err| MeloError::Message(format!("extract_zip_failed: {err}")))?
    } else {
        let dest = PathBuf::from(extract_dir);
        Command::new("tar")
            .arg("-xzf")
            .arg(archive_path)
            .arg("-C")
            .arg(&dest)
            .status()
            .map_err(|err| MeloError::Message(format!("extract_tar_gz_failed: {err}")))?
    };

    if !status.success() {
        return Err(MeloError::Message(format!(
            "extract_archive_exit_status: {status}"
        )));
    }
    Ok(())
}

const fn platform_restart_hint() -> &'static str {
    if cfg!(target_os = "linux") {
        "若通过 systemd 托管常驻服务，请手动重启：systemctl --user restart melo"
    } else if cfg!(target_os = "macos") {
        "若正在运行后台 daemon，请执行：melo daemon restart"
    } else {
        "若正在运行后台 daemon，请执行：melo daemon restart"
    }
}
