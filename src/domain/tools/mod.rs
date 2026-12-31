//! 外部 CLI 工具链统一解析、状态探测与可选托管热更新模块（`ffmpeg` / `yt-dlp`）。
//!
//! 查找优先级（所有外部工具遵循统一顺序）：
//! 1. 显式环境变量或 `config.toml` 配置（如 `MELO_FFMPEG_BIN` / `stream.ffmpeg_path` / `MELO_YTDLP_BIN`）；
//! 2. Melo 数据目录托管二进制（`{data_dir}/tools/<name>`，仅在用户主动安装/更新后存在）；
//! 3. 宿主机系统 `PATH`（宿主机已装则直接复用，绝不重复下载）。

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use flate2::read::GzDecoder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::process::Command;
use tokio::time::timeout;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::core::config::settings::Settings;
use crate::core::error::{MeloError, MeloResult};

const YTDLP_RELEASE_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const FFMPEG_STATIC_RELEASE_API: &str =
    "https://api.github.com/repos/eugeneware/ffmpeg-static/releases/latest";
/// 解压后 `ffmpeg` 单二进制的最大允许体积（256 MiB，防止异常压缩包撑爆内存）。
const MAX_FFMPEG_UNCOMPRESSED_BYTES: usize = 256 * 1024 * 1024;

/// 外部工具解析来源。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolSource {
    /// 来自环境变量或 `config.toml` 显式配置。
    Configured,
    /// 来自 Melo 数据目录 `{data_dir}/tools/` 的托管独立二进制。
    Managed,
    /// 来自宿主机系统 `PATH`。
    SystemPath,
    /// 未检测到可用二进制。
    Missing,
}

/// 单个外部 CLI 工具的运行态信息。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct ExternalToolStatus {
    /// 工具标识（`ffmpeg` / `yt-dlp`）。
    pub name: String,
    /// 当前是否可执行。
    pub available: bool,
    /// 生效来源。
    pub source: ToolSource,
    /// 当前解析到的实际路径或命令名。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// 探测到的版本摘要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// 托管二进制的目标路径（仅支持托管更新的工具返回）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub managed_path: Option<String>,
    /// 托管目录中是否已落盘该工具。
    pub managed_installed: bool,
    /// 是否支持在 WebUI 一键安装 / 更新托管版。
    pub can_manage_update: bool,
    /// 缺失或参考用的安装提示。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub install_hint: Option<String>,
}

/// 系统外部工具链状态快照。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct SystemToolsResponse {
    pub ffmpeg: ExternalToolStatus,
    pub ytdlp: ExternalToolStatus,
}

/// `yt-dlp` 托管版安装/更新结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateYtdlpResponse {
    pub version: String,
    pub path: String,
    pub source: ToolSource,
    pub sha256: String,
}

/// `ffmpeg` 托管版安装/更新结果。
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct UpdateFfmpegResponse {
    pub version: String,
    pub path: String,
    pub source: ToolSource,
    pub sha256: String,
}

/// 从 `Settings` 推导 Melo 运行数据目录（与 `melo.db` 同目录）。
pub fn derive_data_dir(settings: &Settings) -> PathBuf {
    let db_path = settings.database.path.as_std_path();
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 返回 Melo 托管外部工具目录：`{data_dir}/tools`。
pub fn managed_tools_dir(settings: &Settings) -> PathBuf {
    derive_data_dir(settings).join("tools")
}

/// 返回 Melo 独立默认下载收歌目录：`{data_dir}/downloads`。
pub fn default_download_dir(settings: &Settings) -> PathBuf {
    derive_data_dir(settings).join("downloads")
}

/// 返回托管版 `yt-dlp` 二进制目标路径。
pub fn managed_ytdlp_path(settings: &Settings) -> PathBuf {
    let filename = if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    };
    managed_tools_dir(settings).join(filename)
}

/// 返回托管版 `ffmpeg` 二进制目标路径。
pub fn managed_ffmpeg_path(settings: &Settings) -> PathBuf {
    let filename = if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    };
    managed_tools_dir(settings).join(filename)
}

/// 判断工具配置项是否为显式文件路径（含目录分隔符或盘符），而非裸命令名。
fn is_explicit_tool_path(raw: &str) -> bool {
    raw.contains('/')
        || raw.contains('\\')
        || (raw.len() >= 2 && raw.as_bytes()[0].is_ascii_alphabetic() && raw.as_bytes()[1] == b':')
}

/// 按统一优先级解析 `ffmpeg` 可执行路径：
/// `MELO_FFMPEG_BIN` > `settings.stream.ffmpeg_path`（仅当前宿主机存在时生效，失效自动回退并告警）> `{data_dir}/tools/ffmpeg` > `PATH`。
pub fn resolve_ffmpeg_bin(settings: &Settings) -> (PathBuf, ToolSource) {
    let env_bin = std::env::var("MELO_FFMPEG_BIN").ok();
    resolve_ffmpeg_bin_with_env(settings, env_bin.as_deref())
}

fn resolve_ffmpeg_bin_with_env(
    settings: &Settings,
    env_bin: Option<&str>,
) -> (PathBuf, ToolSource) {
    if let Some(trimmed) = env_bin.map(str::trim).filter(|s| !s.is_empty()) {
        return (PathBuf::from(trimmed), ToolSource::Configured);
    }
    if let Some(cfg_path) = settings.stream.ffmpeg_path.as_ref() {
        let raw = cfg_path.as_str().trim();
        if !raw.is_empty() {
            let p = Path::new(raw);
            if is_explicit_tool_path(raw) {
                if p.is_file() {
                    return (p.to_path_buf(), ToolSource::Configured);
                }
                tracing::warn!(
                    configured_path = %raw,
                    "configured stream.ffmpeg_path does not exist on this host; falling back to managed tools or system PATH"
                );
            } else {
                let found = find_in_path(raw).or_else(|| {
                    if cfg!(windows) && !raw.to_ascii_lowercase().ends_with(".exe") {
                        find_in_path(&format!("{raw}.exe"))
                    } else {
                        None
                    }
                });
                if let Some(bin) = found {
                    return (bin, ToolSource::Configured);
                }
                tracing::warn!(
                    configured_command = %raw,
                    "configured stream.ffmpeg_path command was not found in PATH; falling back to managed tools or system PATH"
                );
            }
        }
    }
    let managed = managed_ffmpeg_path(settings);
    if managed.is_file() {
        return (managed, ToolSource::Managed);
    }
    let bin = find_in_path(if cfg!(windows) {
        "ffmpeg.exe"
    } else {
        "ffmpeg"
    })
    .unwrap_or_else(|| PathBuf::from("ffmpeg"));
    (bin, ToolSource::SystemPath)
}

/// 按统一优先级解析 `yt-dlp` 可执行路径：
/// `MELO_YTDLP_BIN` > `{data_dir}/tools/yt-dlp` > `PATH`。
pub fn resolve_ytdlp_bin(settings: &Settings) -> (PathBuf, ToolSource) {
    if let Ok(env_bin) = std::env::var("MELO_YTDLP_BIN") {
        let trimmed = env_bin.trim();
        if !trimmed.is_empty() {
            return (PathBuf::from(trimmed), ToolSource::Configured);
        }
    }
    let managed = managed_ytdlp_path(settings);
    if managed.is_file() {
        return (managed, ToolSource::Managed);
    }
    let bin = find_in_path(if cfg!(windows) {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    })
    .unwrap_or_else(|| PathBuf::from("yt-dlp"));
    (bin, ToolSource::SystemPath)
}

fn find_in_path(program: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(program);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

async fn run_version_probe(bin: &Path, args: &[&str]) -> Option<String> {
    let out = timeout(
        Duration::from_secs(5),
        Command::new(bin)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let first = text
        .lines()
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let compact = first.split(" Copyright").next().unwrap_or(first).trim();
    Some(compact.to_string())
}

/// 探测当前系统中 `ffmpeg` 与 `yt-dlp` 的完整可用状态、来源与实际路径。
pub async fn inspect_system_tools(settings: &Settings) -> SystemToolsResponse {
    let (ffmpeg_bin, ffmpeg_source_hint) = resolve_ffmpeg_bin(settings);
    let (ytdlp_bin, ytdlp_source_hint) = resolve_ytdlp_bin(settings);
    let managed_ytdlp = managed_ytdlp_path(settings);
    let managed_ffmpeg = managed_ffmpeg_path(settings);

    let (ffmpeg_ver, ytdlp_ver) = tokio::join!(
        run_version_probe(&ffmpeg_bin, &["-version"]),
        run_version_probe(&ytdlp_bin, &["--version"]),
    );

    let ffmpeg_can_manage = official_ffmpeg_static_asset_name().is_some();
    let ffmpeg = ExternalToolStatus {
        name: "ffmpeg".to_string(),
        available: ffmpeg_ver.is_some(),
        source: if ffmpeg_ver.is_some() {
            ffmpeg_source_hint
        } else {
            ToolSource::Missing
        },
        path: ffmpeg_ver
            .as_ref()
            .map(|_| ffmpeg_bin.to_string_lossy().into_owned()),
        version: ffmpeg_ver,
        managed_path: ffmpeg_can_manage.then(|| managed_ffmpeg.to_string_lossy().into_owned()),
        managed_installed: managed_ffmpeg.is_file(),
        can_manage_update: ffmpeg_can_manage,
        install_hint: Some(if ffmpeg_can_manage {
            "可复用宿主机已装 ffmpeg（apt / brew / winget），也可点击「安装/切到托管最新版」直接拉取静态构建并校验 SHA256，或在 config.toml 设置 stream.ffmpeg_path".to_string()
        } else {
            "通过系统包管理器安装 ffmpeg（如 apt / brew / winget），或在 config.toml 设置 stream.ffmpeg_path".to_string()
        }),
    };

    let ytdlp = ExternalToolStatus {
        name: "yt-dlp".to_string(),
        available: ytdlp_ver.is_some(),
        source: if ytdlp_ver.is_some() {
            ytdlp_source_hint
        } else {
            ToolSource::Missing
        },
        path: ytdlp_ver
            .as_ref()
            .map(|_| ytdlp_bin.to_string_lossy().into_owned()),
        version: ytdlp_ver,
        managed_path: Some(managed_ytdlp.to_string_lossy().into_owned()),
        managed_installed: managed_ytdlp.is_file(),
        can_manage_update: true,
        install_hint: Some(
            "可复用宿主机已装 yt-dlp，也可点击「安装 / 更新托管版」直接拉取官方独立二进制并校验 SHA256"
                .to_string(),
        ),
    };

    SystemToolsResponse { ffmpeg, ytdlp }
}

/// 返回当前平台对应的官方 `yt-dlp` GitHub Release 独立资产文件名。
pub fn official_ytdlp_asset_name() -> &'static str {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "yt-dlp_linux"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "yt-dlp_linux_aarch64"
    } else if cfg!(target_os = "macos") {
        "yt-dlp_macos"
    } else if cfg!(target_os = "windows") {
        "yt-dlp.exe"
    } else {
        "yt-dlp"
    }
}

/// 从官方 `SHA2-256SUMS` 清单中提取指定资产文件名对应的 SHA-256 十六进制摘要。
pub fn parse_sha256_for_asset(sums_text: &str, asset_name: &str) -> Option<String> {
    for line in sums_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let file = parts.next()?;
        let normalized_file = file.trim_start_matches('*');
        if normalized_file == asset_name
            && hash.len() == 64
            && hash.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// 返回当前平台对应的 `ffmpeg-static` GitHub Release 压缩资产文件名。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Option<&'static str>`：当前受支持平台对应的 `.gz` 资产名；不支持的架构返回 `None`
pub fn official_ffmpeg_static_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("ffmpeg-linux-x64.gz")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("ffmpeg-linux-arm64.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("ffmpeg-darwin-arm64.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        Some("ffmpeg-darwin-x64.gz")
    } else if cfg!(all(
        target_os = "windows",
        any(target_arch = "x86_64", target_arch = "aarch64")
    )) {
        Some("ffmpeg-win32-x64.gz")
    } else {
        None
    }
}

/// 从 GitHub Release JSON 元数据中提取目标资产的 HTTPS 下载地址与 SHA-256 摘要。
///
/// # 参数
/// - `release_json`：GitHub Releases API 返回的 JSON 文本
/// - `asset_name`：目标资产文件名
///
/// # 返回值
/// - `MeloResult<(String, String)>`：`(browser_download_url, sha256_hex_lowercase)`
pub fn parse_github_release_asset(
    release_json: &str,
    asset_name: &str,
) -> MeloResult<(String, String)> {
    let root: serde_json::Value = serde_json::from_str(release_json)
        .map_err(|err| MeloError::Message(format!("ffmpeg_release_meta_invalid_json: {err}")))?;
    let assets = root
        .get("assets")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| MeloError::Message("ffmpeg_release_assets_missing".to_string()))?;

    for asset in assets {
        let name = asset.get("name").and_then(serde_json::Value::as_str);
        if name != Some(asset_name) {
            continue;
        }
        let download_url = asset
            .get("browser_download_url")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|url| url.starts_with("https://"))
            .ok_or_else(|| {
                MeloError::Message(format!("ffmpeg_asset_download_url_invalid:{asset_name}"))
            })?;
        let digest = asset
            .get("digest")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .and_then(|raw| raw.strip_prefix("sha256:"))
            .filter(|hash| hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .ok_or_else(|| {
                MeloError::Message(format!("ffmpeg_asset_sha256_missing:{asset_name}"))
            })?;
        return Ok((download_url.to_string(), digest.to_ascii_lowercase()));
    }

    Err(MeloError::Message(format!(
        "ffmpeg_release_asset_not_found:{asset_name}"
    )))
}

/// 在体积上限约束内解压 gzip 字节流，防止异常归档耗尽内存。
///
/// # 参数
/// - `gz_bytes`：经过 SHA-256 校验的 `.gz` 原始字节
/// - `max_bytes`：允许的最大解压后字节数
///
/// # 返回值
/// - `MeloResult<Vec<u8>>`：解压后的可执行文件字节
pub fn decompress_gzip_bounded(gz_bytes: &[u8], max_bytes: usize) -> MeloResult<Vec<u8>> {
    let decoder = GzDecoder::new(gz_bytes);
    let mut limited = decoder.take((max_bytes as u64).saturating_add(1));
    let mut out = Vec::new();
    limited
        .read_to_end(&mut out)
        .map_err(|err| MeloError::Message(format!("ffmpeg_gzip_decompress_failed: {err}")))?;
    if out.len() > max_bytes {
        return Err(MeloError::Message(format!(
            "ffmpeg_decompressed_size_exceeded: limit {max_bytes} bytes"
        )));
    }
    if out.is_empty() {
        return Err(MeloError::Message("ffmpeg_decompressed_empty".to_string()));
    }
    Ok(out)
}

fn build_toolchain_http_client(
    proxy_url: Option<&str>,
    timeout_secs: u64,
) -> MeloResult<reqwest::Client> {
    let mut client_builder = reqwest::Client::builder()
        .user_agent("melo-toolchain/1.0")
        .timeout(Duration::from_secs(timeout_secs));
    if let Some(proxy) = proxy_url.map(str::trim).filter(|s| !s.is_empty()) {
        let parsed = reqwest::Proxy::all(proxy)
            .map_err(|err| MeloError::Message(format!("invalid_proxy_url: {err}")))?;
        client_builder = client_builder.proxy(parsed);
    }
    client_builder
        .build()
        .map_err(|err| MeloError::Message(format!("http_client_init_failed: {err}")))
}

/// 将已校验通过的临时可执行文件原子替换到最终托管路径（兼容 Windows 覆盖已有文件语义）。
async fn replace_managed_binary(
    tmp_path: &Path,
    final_path: &Path,
    err_prefix: &str,
) -> MeloResult<()> {
    match tokio::fs::rename(tmp_path, final_path).await {
        Ok(()) => Ok(()),
        Err(first_err) => {
            #[cfg(windows)]
            if final_path.exists() && tokio::fs::remove_file(final_path).await.is_ok() {
                if tokio::fs::rename(tmp_path, final_path).await.is_ok() {
                    return Ok(());
                }
            }
            let _ = tokio::fs::remove_file(tmp_path).await;
            Err(MeloError::Message(format!("{err_prefix}: {first_err}")))
        }
    }
}

/// 从官方 GitHub Release 下载最新 `yt-dlp` 独立二进制，校验 `SHA2-256SUMS` 与 `--version` 后
/// 原子写入 `{data_dir}/tools/yt-dlp`。
pub async fn install_or_update_managed_ytdlp(
    settings: &Settings,
    proxy_url: Option<&str>,
) -> MeloResult<UpdateYtdlpResponse> {
    let asset = official_ytdlp_asset_name();
    let sums_url = format!("{YTDLP_RELEASE_BASE}/SHA2-256SUMS");
    let bin_url = format!("{YTDLP_RELEASE_BASE}/{asset}");

    let client = build_toolchain_http_client(proxy_url, 180)?;

    let sums_resp = client
        .get(&sums_url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("yt_dlp_checksums_fetch_failed: {err}")))?;
    if !sums_resp.status().is_success() {
        return Err(MeloError::Message(format!(
            "yt_dlp_checksums_http_{}",
            sums_resp.status().as_u16()
        )));
    }
    let sums_text = sums_resp
        .text()
        .await
        .map_err(|err| MeloError::Message(format!("yt_dlp_checksums_read_failed: {err}")))?;
    let expected_sha = parse_sha256_for_asset(&sums_text, asset)
        .ok_or_else(|| MeloError::Message(format!("yt_dlp_checksum_missing_for_asset:{asset}")))?;

    let bin_resp = client
        .get(&bin_url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("yt_dlp_binary_fetch_failed: {err}")))?;
    if !bin_resp.status().is_success() {
        return Err(MeloError::Message(format!(
            "yt_dlp_binary_http_{}",
            bin_resp.status().as_u16()
        )));
    }
    let bytes = bin_resp
        .bytes()
        .await
        .map_err(|err| MeloError::Message(format!("yt_dlp_binary_read_failed: {err}")))?;
    if bytes.is_empty() {
        return Err(MeloError::Message("yt_dlp_binary_empty".to_string()));
    }

    let actual_sha = sha256_hex(&bytes);
    if actual_sha != expected_sha {
        return Err(MeloError::Message(format!(
            "yt_dlp_sha256_mismatch: expected {expected_sha}, got {actual_sha}"
        )));
    }

    let tools_dir = managed_tools_dir(settings);
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|err| MeloError::Message(format!("tools_dir_create_failed: {err}")))?;

    let final_path = managed_ytdlp_path(settings);
    let tmp_path = tools_dir.join(format!(".yt-dlp.tmp.{}", Uuid::new_v4()));
    tokio::fs::write(&tmp_path, &bytes)
        .await
        .map_err(|err| MeloError::Message(format!("yt_dlp_write_failed: {err}")))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        tokio::fs::set_permissions(&tmp_path, perms)
            .await
            .map_err(|err| MeloError::Message(format!("yt_dlp_chmod_failed: {err}")))?;
    }

    let Some(version) = run_version_probe(&tmp_path, &["--version"]).await else {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(MeloError::Message(
            "yt_dlp_binary_verification_failed".to_string(),
        ));
    };

    replace_managed_binary(&tmp_path, &final_path, "yt_dlp_install_failed").await?;

    Ok(UpdateYtdlpResponse {
        version,
        path: final_path.to_string_lossy().into_owned(),
        source: ToolSource::Managed,
        sha256: actual_sha,
    })
}

/// 删除 `{data_dir}/tools/yt-dlp` 托管二进制，使 Melo 立即回退复用系统 `PATH` 中的 `yt-dlp`。
pub async fn remove_managed_ytdlp(settings: &Settings) -> MeloResult<SystemToolsResponse> {
    let target = managed_ytdlp_path(settings);
    if target.exists() {
        tokio::fs::remove_file(&target)
            .await
            .map_err(|err| MeloError::Message(format!("remove_managed_ytdlp_failed: {err}")))?;
    }
    Ok(inspect_system_tools(settings).await)
}

/// 从 `ffmpeg-static` GitHub Release 拉取当前平台的静态 `ffmpeg` 压缩二进制，
/// 校验 GitHub 资产 `sha256` 摘要、安全解压并执行 `-version` 验证后，
/// 原子写入 `{data_dir}/tools/ffmpeg`（Windows 为 `ffmpeg.exe`）。
///
/// # 参数
/// - `settings`：全局配置（用于定位 `{data_dir}/tools`）
/// - `proxy_url`：可选 HTTP/SOCKS 代理地址
///
/// # 返回值
/// - `MeloResult<UpdateFfmpegResponse>`：安装/更新后的托管版 `ffmpeg` 信息与压缩包 SHA-256
pub async fn install_or_update_managed_ffmpeg(
    settings: &Settings,
    proxy_url: Option<&str>,
) -> MeloResult<UpdateFfmpegResponse> {
    let asset = official_ffmpeg_static_asset_name().ok_or_else(|| {
        MeloError::Message(
            "ffmpeg_managed_unsupported_platform: 请通过系统包管理器安装 ffmpeg".to_string(),
        )
    })?;

    let client = build_toolchain_http_client(proxy_url, 300)?;

    let meta_resp = client
        .get(FFMPEG_STATIC_RELEASE_API)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("ffmpeg_release_meta_fetch_failed: {err}")))?;
    if !meta_resp.status().is_success() {
        return Err(MeloError::Message(format!(
            "ffmpeg_release_meta_http_{}",
            meta_resp.status().as_u16()
        )));
    }
    let meta_text = meta_resp
        .text()
        .await
        .map_err(|err| MeloError::Message(format!("ffmpeg_release_meta_read_failed: {err}")))?;
    let (download_url, expected_sha) = parse_github_release_asset(&meta_text, asset)?;

    let bin_resp = client
        .get(&download_url)
        .send()
        .await
        .map_err(|err| MeloError::Message(format!("ffmpeg_binary_fetch_failed: {err}")))?;
    if !bin_resp.status().is_success() {
        return Err(MeloError::Message(format!(
            "ffmpeg_binary_http_{}",
            bin_resp.status().as_u16()
        )));
    }
    let gz_bytes = bin_resp
        .bytes()
        .await
        .map_err(|err| MeloError::Message(format!("ffmpeg_binary_read_failed: {err}")))?;
    if gz_bytes.is_empty() {
        return Err(MeloError::Message("ffmpeg_binary_empty".to_string()));
    }

    let actual_sha = sha256_hex(&gz_bytes);
    if actual_sha != expected_sha {
        return Err(MeloError::Message(format!(
            "ffmpeg_sha256_mismatch: expected {expected_sha}, got {actual_sha}"
        )));
    }

    let decompressed = tokio::task::spawn_blocking(move || {
        decompress_gzip_bounded(&gz_bytes, MAX_FFMPEG_UNCOMPRESSED_BYTES)
    })
    .await
    .map_err(|err| MeloError::Message(format!("ffmpeg_decompress_task_failed: {err}")))??;

    let tools_dir = managed_tools_dir(settings);
    tokio::fs::create_dir_all(&tools_dir)
        .await
        .map_err(|err| MeloError::Message(format!("tools_dir_create_failed: {err}")))?;

    let final_path = managed_ffmpeg_path(settings);
    let tmp_name = if cfg!(windows) {
        format!(".ffmpeg.tmp.{}.exe", Uuid::new_v4())
    } else {
        format!(".ffmpeg.tmp.{}", Uuid::new_v4())
    };
    let tmp_path = tools_dir.join(tmp_name);
    tokio::fs::write(&tmp_path, &decompressed)
        .await
        .map_err(|err| MeloError::Message(format!("ffmpeg_write_failed: {err}")))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = std::fs::Permissions::from_mode(0o755);
        tokio::fs::set_permissions(&tmp_path, perms)
            .await
            .map_err(|err| MeloError::Message(format!("ffmpeg_chmod_failed: {err}")))?;
    }

    let Some(version) = run_version_probe(&tmp_path, &["-version"]).await else {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(MeloError::Message(
            "ffmpeg_binary_verification_failed".to_string(),
        ));
    };

    replace_managed_binary(&tmp_path, &final_path, "ffmpeg_install_failed").await?;

    Ok(UpdateFfmpegResponse {
        version,
        path: final_path.to_string_lossy().into_owned(),
        source: ToolSource::Managed,
        sha256: actual_sha,
    })
}

/// 删除 `{data_dir}/tools/ffmpeg` 托管二进制，使 Melo 立即回退复用系统 `PATH` 中的 `ffmpeg`。
///
/// # 参数
/// - `settings`：全局配置
///
/// # 返回值
/// - `MeloResult<SystemToolsResponse>`：移除后的外部工具链状态快照
pub async fn remove_managed_ffmpeg(settings: &Settings) -> MeloResult<SystemToolsResponse> {
    let target = managed_ffmpeg_path(settings);
    if target.exists() {
        tokio::fs::remove_file(&target)
            .await
            .map_err(|err| MeloError::Message(format!("remove_managed_ffmpeg_failed: {err}")))?;
    }
    Ok(inspect_system_tools(settings).await)
}

#[cfg(test)]
mod tests;
