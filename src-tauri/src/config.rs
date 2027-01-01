//! 桌面端本机壳体偏好设置与远端服务端 Profile 管理（保存在 `<config_dir>/melo/desktop.json`）。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use specta::Type;

#[cfg(test)]
mod tests;

/// 桌面端当前运行模式：本机独立模式 vs 远端自托管服务端（Online-First + 离线只读兜底）。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionMode {
    /// 仅连接本机内置 sidecar daemon，与远端服务端无关。
    #[default]
    Local,
    /// 连接选定的远端 Melo 服务端 Profile（本地缓存池独立隔离）。
    Remote,
}

/// 桌面主窗口驻留与 WebView 内存治理策略（与本地/远端连接模式正交）。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum DesktopWindowMemoryPolicy {
    /// 常驻秒开（默认）：关闭主窗口仅执行 `hide()`，保留 WebView 实例，恢复零延迟。
    #[default]
    HideToTray,
    /// 闲置自动释放 WebView：隐藏到托盘超过可配置分钟数后自动销毁主 WebView，再次打开按需重建。
    IdleDestroyWebview,
    /// 关闭即释放 WebView：点击关闭按钮直接销毁主 WebView，仅保留轻量 Rust 托盘壳与后台播放。
    DestroyOnClose,
    /// 纯 WebUI 无头托盘模式：启动不展示主 WebView，通过托盘在系统浏览器访问服务端 WebUI。
    WebuiTrayOnly,
}

/// 闲置自动销毁主 WebView 的默认倒计时（分钟）。
pub const DEFAULT_IDLE_DESTROY_MINUTES: u32 = 15;
/// 闲置自动销毁主 WebView 的最小允许分钟数。
pub const MIN_IDLE_DESTROY_MINUTES: u32 = 1;
/// 闲置自动销毁主 WebView 的最大允许分钟数。
pub const MAX_IDLE_DESTROY_MINUTES: u32 = 240;

/// 将闲置销毁倒计时（分钟）夹紧到合法范围 `[1, 240]`。
///
/// # 参数
/// - `minutes`：原始分钟数
///
/// # 返回值
/// - `u32`：夹紧后的分钟数
pub const fn clamp_idle_destroy_minutes(minutes: u32) -> u32 {
    if minutes < MIN_IDLE_DESTROY_MINUTES {
        MIN_IDLE_DESTROY_MINUTES
    } else if minutes > MAX_IDLE_DESTROY_MINUTES {
        MAX_IDLE_DESTROY_MINUTES
    } else {
        minutes
    }
}

/// 桌面端离线音频缓存音质档位（按网络带宽与本地存储空间场景配置）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum OfflineCacheQuality {
    Original,
    High,
    Balanced,
    Saver,
}

/// 桌面端离线音频缓存目标封装格式。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum OfflineCacheFormat {
    /// 保留原文件编码封装（FLAC / WAV / MP3 等）。
    Original,
    /// 256k / 192k AAC（`.m4a` + faststart，兼顾省空间与跨播放器 100% 明文可读）。
    M4a,
}

/// 远端模式播放时的自动边播边存策略。
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum AutoCacheMode {
    /// 边播边存：远端播放未命中缓存时流式写入 Auto LRU 缓存池（默认）。
    #[default]
    Auto,
    /// 仅手动固定：仅在用户显式点击「固定离线」或手动下载时落盘。
    Manual,
    /// 关闭自动缓存：不自动写入新缓存（已存在的缓存/固定曲目仍可优先命中播放）。
    Off,
}

/// 单个远端自托管 Melo 服务端档案（Profile）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(default)]
pub struct RemoteServerProfile {
    /// 稳定 Profile ID（用作缓存子目录 `<cache>/profiles/<id>/`）。
    pub id: String,
    /// 展示名称（如 `家庭 NAS 曲库`）。
    pub name: String,
    /// 服务端基础地址（如 `http://melo.internal`）。
    pub base_url: String,
    /// 单 Bearer Token（保存在本机用户配置目录，绝不写入日志）。
    pub token: String,
    /// 边听边缓存与离线下载默认音质档位。
    pub cache_quality: OfflineCacheQuality,
    /// 缓存目标封装格式。
    pub cache_format: OfflineCacheFormat,
    /// 自动边听边缓存池（Auto LRU）字节上限；固定离线区不受此上限淘汰。
    #[specta(type = specta_typescript::Number)]
    pub max_auto_cache_bytes: u64,
    /// 远端播放时的自动缓存策略（`auto` 边播边存 / `manual` 仅手动固定 / `off` 关闭）。
    #[serde(default)]
    pub auto_cache_mode: AutoCacheMode,
}

impl Default for RemoteServerProfile {
    fn default() -> Self {
        let (quality, format, max_bytes) = default_cache_policy();
        Self {
            id: String::new(),
            name: String::new(),
            base_url: String::new(),
            token: String::new(),
            cache_quality: quality,
            cache_format: format,
            max_auto_cache_bytes: max_bytes,
            auto_cache_mode: AutoCacheMode::Auto,
        }
    }
}

/// 返回中性的默认离线缓存策略（与桌面端默认流媒体音质保持一致，不按操作系统或设备类型硬编码刻板推荐）：
/// - 默认音质：`Original`（原档无损直出）
/// - 默认封装：`Original`
/// - 默认 Auto LRU 上限：`2048 MiB`（`2 GiB`）
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `(OfflineCacheQuality, OfflineCacheFormat, u64)`：默认音质、格式与 Auto LRU 字节上限
pub const fn default_cache_policy() -> (OfflineCacheQuality, OfflineCacheFormat, u64) {
    (
        OfflineCacheQuality::Original,
        OfflineCacheFormat::Original,
        2 * 1024 * 1024 * 1024,
    )
}

/// 桌面窗口坐标快照（逻辑/物理屏幕位置，用于多屏安全恢复）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct WindowPosition {
    pub x: i32,
    pub y: i32,
}

/// 桌面主窗口几何信息快照（尺寸 + 坐标）。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Type)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

/// 桌面端壳体持久化偏好。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Type)]
#[serde(default)]
pub struct DesktopPrefs {
    /// 点击主窗口关闭按钮（`×`）时是否最小化到系统托盘继续后台播放（默认 true）。
    pub close_to_tray: bool,
    /// 主窗口驻留与 WebView 内存治理策略（默认 `hide_to_tray`）。
    pub window_memory_policy: DesktopWindowMemoryPolicy,
    /// 闲置自动销毁主 WebView 的倒计时分钟数（范围 `[1, 240]`，默认 15）。
    pub idle_destroy_minutes: u32,
    /// 进入纯 WebUI 省内存模式时是否同步关闭独立桌面悬浮歌词窗（默认 false）。
    pub close_lyrics_on_webui_mode: bool,
    /// 当前数据源连接模式（本机独立 vs 远端服务端）。
    pub connection_mode: ConnectionMode,
    /// 远端模式下当前激活的 Profile ID。
    pub active_profile_id: Option<String>,
    /// 已保存的远端 Melo 服务端 Profile 列表。
    pub remote_profiles: Vec<RemoteServerProfile>,
    /// 进入迷你模式或销毁主 WebView 前记忆的主窗口尺寸与坐标。
    pub main_bounds: Option<WindowBounds>,
    /// 上一次迷你胶囊窗口的屏幕坐标。
    pub mini_position: Option<WindowPosition>,
    /// 上一次独立桌面悬浮歌词窗口的屏幕坐标（向后兼容旧版配置）。
    pub lyrics_position: Option<WindowPosition>,
    /// 上一次独立桌面悬浮歌词窗口的完整尺寸与坐标快照。
    #[serde(default)]
    pub lyrics_bounds: Option<WindowBounds>,
    /// 全局默认自动缓存策略（新建远端 Profile 沿用或未指定 Profile 时兜底）。
    #[serde(default)]
    pub auto_cache_mode: AutoCacheMode,
}

impl Default for DesktopPrefs {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            window_memory_policy: DesktopWindowMemoryPolicy::HideToTray,
            idle_destroy_minutes: DEFAULT_IDLE_DESTROY_MINUTES,
            close_lyrics_on_webui_mode: false,
            connection_mode: ConnectionMode::Local,
            active_profile_id: None,
            remote_profiles: Vec::new(),
            main_bounds: None,
            mini_position: None,
            lyrics_position: None,
            lyrics_bounds: None,
            auto_cache_mode: AutoCacheMode::Auto,
        }
    }
}

/// 运行期托管的桌面端偏好与退出标志。
pub struct DesktopPrefsState {
    prefs: Mutex<DesktopPrefs>,
    path: PathBuf,
    /// 显式触发「退出 Melo」时置为 true，避免被 `CloseRequested` 最小化到托盘拦截。
    quitting: Mutex<bool>,
}

impl DesktopPrefsState {
    /// 从默认路径加载桌面端偏好（文件不存在或解析失败时优雅回退默认值）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `Self`：初始化完成的偏好状态容器
    pub fn load_default() -> Self {
        let path = default_prefs_path();
        let prefs = load_from_path(&path);
        Self {
            prefs: Mutex::new(prefs),
            path,
            quitting: Mutex::new(false),
        }
    }

    /// 使用指定配置文件路径初始化偏好状态容器（供单元测试隔离使用）。
    ///
    /// # 参数
    /// - `path`：自定义配置文件路径
    ///
    /// # 返回值
    /// - `Self`：初始化完成的偏好状态容器
    pub fn load_at(path: PathBuf) -> Self {
        let prefs = load_from_path(&path);
        Self {
            prefs: Mutex::new(prefs),
            path,
            quitting: Mutex::new(false),
        }
    }

    /// 读取当前生效的桌面偏好快照。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `DesktopPrefs`：当前偏好副本
    pub fn snapshot(&self) -> DesktopPrefs {
        self.prefs.lock().map(|g| g.clone()).unwrap_or_default()
    }

    /// 更新 `close_to_tray` 偏好并原子落盘。
    ///
    /// # 参数
    /// - `enabled`：是否开启关闭窗口最小化到托盘
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照或落盘错误
    pub fn set_close_to_tray(&self, enabled: bool) -> Result<DesktopPrefs, String> {
        self.mutate_and_save(|prefs| {
            prefs.close_to_tray = enabled;
            Ok(())
        })
    }

    /// 更新主窗口驻留 / WebView 内存治理策略并原子落盘。
    ///
    /// # 参数
    /// - `policy`：目标窗口内存策略（4 档）
    /// - `idle_destroy_minutes`：可选闲置销毁倒计时分钟数（自动夹紧至 `[1, 240]`）
    /// - `close_lyrics_on_webui_mode`：可选「进入 WebUI 模式时同步关闭桌面歌词窗」开关
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
    pub fn set_window_memory_policy(
        &self,
        policy: DesktopWindowMemoryPolicy,
        idle_destroy_minutes: Option<u32>,
        close_lyrics_on_webui_mode: Option<bool>,
    ) -> Result<DesktopPrefs, String> {
        self.mutate_and_save(|prefs| {
            prefs.window_memory_policy = policy;
            if let Some(minutes) = idle_destroy_minutes {
                prefs.idle_destroy_minutes = clamp_idle_destroy_minutes(minutes);
            }
            if let Some(close_lyrics) = close_lyrics_on_webui_mode {
                prefs.close_lyrics_on_webui_mode = close_lyrics;
            }
            Ok(())
        })
    }

    /// 更新自动缓存策略（`profile_id` 为 `Some` 时更新对应远端 Profile，为 `None` 时更新全局默认策略）并原子落盘。
    ///
    /// # 参数
    /// - `profile_id`：可选远端 Profile ID
    /// - `mode`：目标自动缓存模式（`Auto` / `Manual` / `Off`）
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
    pub fn set_auto_cache_mode(
        &self,
        profile_id: Option<&str>,
        mode: AutoCacheMode,
    ) -> Result<DesktopPrefs, String> {
        self.mutate_and_save(|prefs| {
            if let Some(pid) = profile_id.map(str::trim).filter(|s| !s.is_empty()) {
                let Some(profile) = prefs.remote_profiles.iter_mut().find(|p| p.id == pid) else {
                    return Err(format!("remote profile not found: {pid}"));
                };
                profile.auto_cache_mode = mode;
            } else {
                prefs.auto_cache_mode = mode;
            }
            Ok(())
        })
    }

    /// 切换桌面端数据源模式（本机独立 vs 指定远端 Profile）并原子落盘。
    ///
    /// # 参数
    /// - `mode`：目标连接模式
    /// - `active_profile_id`：远端模式下的目标 Profile ID
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
    pub fn set_connection_mode(
        &self,
        mode: ConnectionMode,
        active_profile_id: Option<String>,
    ) -> Result<DesktopPrefs, String> {
        self.mutate_and_save(|prefs| {
            if mode == ConnectionMode::Remote {
                let target = active_profile_id
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| "remote mode requires an active_profile_id".to_string())?;
                if !prefs.remote_profiles.iter().any(|p| p.id == target) {
                    return Err(format!("remote profile not found: {target}"));
                }
                prefs.active_profile_id = Some(target.to_string());
            } else if active_profile_id.is_some() {
                prefs.active_profile_id = active_profile_id;
            }
            prefs.connection_mode = mode;
            Ok(())
        })
    }

    /// 新增或更新一个远端 Melo 服务端 Profile 并原子落盘。
    ///
    /// # 参数
    /// - `profile`：待保存的远端档案（`id` 为空时自动生成安全唯一 ID）
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：保存后的最新完整偏好快照
    pub fn upsert_remote_profile(
        &self,
        mut profile: RemoteServerProfile,
    ) -> Result<DesktopPrefs, String> {
        profile.name = profile.name.trim().to_string();
        profile.base_url = profile.base_url.trim().trim_end_matches('/').to_string();
        profile.token = profile.token.trim().to_string();
        if profile.name.is_empty() {
            return Err("profile name cannot be empty".to_string());
        }
        if !profile.base_url.starts_with("http://") && !profile.base_url.starts_with("https://") {
            return Err("profile base_url must start with http:// or https://".to_string());
        }
        if profile.max_auto_cache_bytes < 64 * 1024 * 1024 {
            profile.max_auto_cache_bytes = 64 * 1024 * 1024;
        }
        if profile.id.trim().is_empty() {
            profile.id = format!("srv-{}", &uuid::Uuid::new_v4().simple().to_string()[..12]);
        } else {
            profile.id = sanitize_profile_id(&profile.id);
        }

        self.mutate_and_save(|prefs| {
            if let Some(existing) = prefs
                .remote_profiles
                .iter_mut()
                .find(|p| p.id == profile.id)
            {
                *existing = profile;
            } else {
                prefs.remote_profiles.push(profile);
            }
            Ok(())
        })
    }

    /// 删除指定远端 Profile（若恰为当前激活 Profile，自动安全切回本机模式）。
    ///
    /// # 参数
    /// - `profile_id`：待删除 Profile ID
    ///
    /// # 返回值
    /// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
    pub fn delete_remote_profile(&self, profile_id: &str) -> Result<DesktopPrefs, String> {
        let target = profile_id.trim();
        self.mutate_and_save(|prefs| {
            prefs.remote_profiles.retain(|p| p.id != target);
            if prefs.active_profile_id.as_deref() == Some(target) {
                prefs.active_profile_id = None;
                prefs.connection_mode = ConnectionMode::Local;
            }
            Ok(())
        })
    }

    /// 按 ID 查找远端 Profile。
    ///
    /// # 参数
    /// - `profile_id`：Profile ID
    ///
    /// # 返回值
    /// - `Option<RemoteServerProfile>`：匹配档案副本
    pub fn find_profile(&self, profile_id: &str) -> Option<RemoteServerProfile> {
        self.snapshot()
            .remote_profiles
            .into_iter()
            .find(|p| p.id == profile_id)
    }

    /// 保存主窗口几何尺寸与坐标。
    ///
    /// # 参数
    /// - `bounds`：主窗口尺寸与坐标
    ///
    /// # 返回值
    /// - `Result<(), String>`：原子落盘结果
    pub fn save_main_bounds(&self, bounds: WindowBounds) -> Result<(), String> {
        let _ = self.mutate_and_save(|prefs| {
            prefs.main_bounds = Some(bounds);
            Ok(())
        })?;
        Ok(())
    }

    /// 保存迷你模式胶囊窗口坐标。
    ///
    /// # 参数
    /// - `pos`：迷你窗口左上角坐标
    ///
    /// # 返回值
    /// - `Result<(), String>`：原子落盘结果
    pub fn save_mini_position(&self, pos: WindowPosition) -> Result<(), String> {
        let _ = self.mutate_and_save(|prefs| {
            prefs.mini_position = Some(pos);
            Ok(())
        })?;
        Ok(())
    }

    /// 保存独立桌面悬浮歌词窗口坐标。
    ///
    /// # 参数
    /// - `pos`：歌词窗口左上角坐标
    ///
    /// # 返回值
    /// - `Result<(), String>`：原子落盘结果
    pub fn save_lyrics_position(&self, pos: WindowPosition) -> Result<(), String> {
        let _ = self.mutate_and_save(|prefs| {
            prefs.lyrics_position = Some(pos);
            Ok(())
        })?;
        Ok(())
    }

    /// 保存独立桌面悬浮歌词窗口的完整尺寸与坐标快照（同时回写 `lyrics_position` 保持旧版兼容）。
    ///
    /// # 参数
    /// - `bounds`：歌词窗口尺寸与坐标
    ///
    /// # 返回值
    /// - `Result<(), String>`：原子落盘结果
    pub fn save_lyrics_bounds(&self, bounds: WindowBounds) -> Result<(), String> {
        let _ = self.mutate_and_save(|prefs| {
            prefs.lyrics_bounds = Some(bounds);
            prefs.lyrics_position = Some(WindowPosition {
                x: bounds.x,
                y: bounds.y,
            });
            Ok(())
        })?;
        Ok(())
    }

    /// 标记应用正在执行真正的进程退出（托盘「退出」或前端显式调用退出）。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - 无
    pub fn mark_quitting(&self) {
        if let Ok(mut guard) = self.quitting.lock() {
            *guard = true;
        }
    }

    /// 返回当前是否已进入显式退出流程。
    ///
    /// # 参数
    /// - 无
    ///
    /// # 返回值
    /// - `bool`：显式退出中为 `true`
    pub fn is_quitting(&self) -> bool {
        self.quitting.lock().map(|g| *g).unwrap_or(false)
    }

    fn mutate_and_save<F>(&self, f: F) -> Result<DesktopPrefs, String>
    where
        F: FnOnce(&mut DesktopPrefs) -> Result<(), String>,
    {
        let updated = {
            let mut guard = self
                .prefs
                .lock()
                .map_err(|_| "desktop prefs lock poisoned".to_string())?;
            let mut draft = guard.clone();
            f(&mut draft)?;
            *guard = draft.clone();
            draft
        };
        save_to_path(&self.path, &updated)?;
        Ok(updated)
    }
}

/// 将 Profile ID 规范化为仅含字母、数字、`-` 与 `_` 的安全目录名。
///
/// # 参数
/// - `raw`：原始 ID 文本
///
/// # 返回值
/// - `String`：安全目录片段
pub fn sanitize_profile_id(raw: &str) -> String {
    let cleaned: String = raw
        .trim()
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        format!("srv-{}", &uuid::Uuid::new_v4().simple().to_string()[..12])
    } else {
        cleaned
    }
}

/// 解析默认桌面端偏好配置文件路径（`<config_dir>/melo/desktop.json`）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `PathBuf`：配置文件绝对路径
pub fn default_prefs_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("melo")
        .join("desktop.json")
}

/// 解析当前活跃 Melo 服务端的基础 URL 与可选 Bearer Token（供浏览器 WebUI 打开与无主窗播控路由共用）。
///
/// - `ConnectionMode::Remote`：优先取当前激活远端 Profile 的 `base_url` 与非空 `token`；
/// - `ConnectionMode::Local` 或远端 Profile 缺失/地址为空时：安全回退至本机 `daemon_base_url`。
///
/// # 参数
/// - `prefs`：当前桌面偏好快照
/// - `daemon_base_url`：本机 daemon sidecar 基础 URL（如 `http://127.0.0.1:38123`）
///
/// # 返回值
/// - `(String, Option<String>)`：规范化后的基础 URL（不含尾随 `/`）与可选 Bearer Token
pub fn resolve_active_server_target(
    prefs: &DesktopPrefs,
    daemon_base_url: &str,
) -> (String, Option<String>) {
    if prefs.connection_mode == ConnectionMode::Remote
        && let Some(active_id) = prefs.active_profile_id.as_deref()
        && let Some(profile) = prefs.remote_profiles.iter().find(|p| p.id == active_id)
    {
        let remote_url = profile.base_url.trim().trim_end_matches('/');
        if !remote_url.is_empty() {
            let token = profile.token.trim();
            let bearer = if token.is_empty() {
                None
            } else {
                Some(token.to_string())
            };
            return (remote_url.to_string(), bearer);
        }
    }

    let local = daemon_base_url.trim().trim_end_matches('/');
    let resolved = if local.is_empty() {
        crate::daemon::DEFAULT_DAEMON_BASE_URL.to_string()
    } else {
        local.to_string()
    };
    (resolved, None)
}

/// 解析当前活跃的 Melo WebUI 浏览器访问地址。
///
/// - 本机模式：返回本机 `daemon_base_url`（如 `http://127.0.0.1:38123`）；
/// - 远端模式：返回当前激活远端 Profile 的 `base_url`（缺失时安全回退至 `daemon_base_url`）。
///
/// # 参数
/// - `prefs`：当前桌面偏好快照
/// - `daemon_base_url`：本机 daemon 基础 URL
///
/// # 返回值
/// - `String`：规范化后的 WebUI URL
pub fn resolve_active_webui_url(prefs: &DesktopPrefs, daemon_base_url: &str) -> String {
    resolve_active_server_target(prefs, daemon_base_url).0
}

/// 从指定路径读取桌面端偏好；文件缺失或损坏时返回默认配置。
///
/// # 参数
/// - `path`：配置文件路径
///
/// # 返回值
/// - `DesktopPrefs`：解析结果或默认偏好
pub fn load_from_path(path: &Path) -> DesktopPrefs {
    let Ok(raw) = fs::read_to_string(path) else {
        return DesktopPrefs::default();
    };
    let mut prefs: DesktopPrefs = serde_json::from_str(&raw).unwrap_or_default();
    prefs.idle_destroy_minutes = clamp_idle_destroy_minutes(prefs.idle_destroy_minutes);
    prefs
}

/// 将桌面端偏好以临时文件 + 重命名的方式原子写入磁盘。
///
/// # 参数
/// - `path`：目标文件路径
/// - `prefs`：待持久化偏好
///
/// # 返回值
/// - `Result<(), String>`：写入成功返回 `Ok(())`
pub fn save_to_path(path: &Path, prefs: &DesktopPrefs) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|err| format!("create desktop config dir failed: {err}"))?;
    }
    let payload = serde_json::to_string_pretty(prefs)
        .map_err(|err| format!("serialize desktop prefs failed: {err}"))?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, payload).map_err(|err| format!("write desktop prefs tmp failed: {err}"))?;
    fs::rename(&tmp, path).map_err(|err| format!("commit desktop prefs failed: {err}"))?;
    Ok(())
}
