//! 桌面端自动更新（基于 `tauri-plugin-updater`，支持 Ed25519 验签与可选镜像前缀）。

use serde::{Deserialize, Serialize};
use specta::Type;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

#[cfg(test)]
mod tests;

/// 默认 GitHub Releases `latest.json` 更新清单地址。
pub const DEFAULT_UPDATER_ENDPOINT: &str =
    "https://github.com/mudssky/melo/releases/latest/download/latest.json";

/// 返回给前端的桌面端更新检查结果。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct DesktopUpdateInfo {
    /// 当前运行版本。
    pub current_version: String,
    /// 是否发现可安装的新版本。
    pub available: bool,
    /// 目标新版本号（无更新时为 `None`）。
    pub version: Option<String>,
    /// 发布说明（Release Notes）。
    pub notes: Option<String>,
    /// 发布日期文本。
    pub pub_date: Option<String>,
    /// 是否已配置有效的 Ed25519 更新公钥（未配置时提示仅展示占位，不打断正常使用）。
    pub configured: bool,
}

/// 按可选镜像前缀拼装 `latest.json` 下载端点 URL。
///
/// # 参数
/// - `mirror_prefix`：可选镜像代理前缀（如 `https://gh-proxy.org/`）
///
/// # 返回值
/// - `String`：最终 `latest.json` URL
pub fn resolve_updater_endpoint(mirror_prefix: Option<&str>) -> String {
    match mirror_prefix.map(str::trim).filter(|s| !s.is_empty()) {
        Some(prefix) => format!(
            "{}/{DEFAULT_UPDATER_ENDPOINT}",
            prefix.trim_end_matches('/')
        ),
        None => DEFAULT_UPDATER_ENDPOINT.to_string(),
    }
}

/// 静默检查桌面端是否有新版本可更新（不弹窗、不中断播放）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `mirror_prefix`：可选镜像前缀
///
/// # 返回值
/// - `Result<DesktopUpdateInfo, String>`：检查结果摘要
pub async fn check_desktop_update(
    app: &AppHandle,
    mirror_prefix: Option<&str>,
) -> Result<DesktopUpdateInfo, String> {
    let current_version = app.package_info().version.to_string();
    let endpoint_str = resolve_updater_endpoint(mirror_prefix);
    let endpoint = tauri::Url::parse(&endpoint_str)
        .map_err(|err| format!("invalid updater endpoint url: {err}"))?;

    let builder = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|err| format!("configure updater endpoint failed: {err}"))?;

    let updater = match builder.build() {
        Ok(u) => u,
        Err(err) => {
            // 未配置 Ed25519 pubkey 时温和降级，避免开发态报错打扰用户
            log::info!("desktop updater not configured yet: {err}");
            return Ok(DesktopUpdateInfo {
                current_version,
                available: false,
                version: None,
                notes: None,
                pub_date: None,
                configured: false,
            });
        }
    };

    let update = updater
        .check()
        .await
        .map_err(|err| format!("check desktop update failed: {err}"))?;

    match update {
        Some(info) => Ok(DesktopUpdateInfo {
            current_version,
            available: true,
            version: Some(info.version.clone()),
            notes: info.body.clone(),
            pub_date: info.date.map(|d| d.to_string()),
            configured: true,
        }),
        None => Ok(DesktopUpdateInfo {
            current_version,
            available: false,
            version: None,
            notes: None,
            pub_date: None,
            configured: true,
        }),
    }
}

/// 下载、校验 Ed25519 签名、安装新版本并重启桌面端应用。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `mirror_prefix`：可选镜像前缀
///
/// # 返回值
/// - `Result<bool, String>`：若有更新且已触发安装返回 `Ok(true)`；无可用更新返回 `Ok(false)`
pub async fn install_desktop_update(
    app: &AppHandle,
    mirror_prefix: Option<&str>,
) -> Result<bool, String> {
    let endpoint_str = resolve_updater_endpoint(mirror_prefix);
    let endpoint = tauri::Url::parse(&endpoint_str)
        .map_err(|err| format!("invalid updater endpoint url: {err}"))?;

    let updater = app
        .updater_builder()
        .endpoints(vec![endpoint])
        .map_err(|err| format!("configure updater endpoint failed: {err}"))?
        .build()
        .map_err(|err| format!("updater not configured (missing pubkey?): {err}"))?;

    let Some(update) = updater
        .check()
        .await
        .map_err(|err| format!("check desktop update failed: {err}"))?
    else {
        return Ok(false);
    };

    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|err| format!("download and install update failed: {err}"))?;

    app.restart();
}
