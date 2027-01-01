//! 暴露给前端的 `tauri-specta` 强类型 IPC 命令集合。

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_specta::Event;

use crate::config::{
    AutoCacheMode, ConnectionMode, DesktopPrefs, DesktopPrefsState, DesktopWindowMemoryPolicy,
    RemoteServerProfile, WindowPosition, default_cache_policy, default_prefs_path,
};
use crate::daemon::{DaemonSidecarStatus, DaemonState, stop_daemon_sidecar, sync_sidecar_for_mode};
use crate::events::{DesktopLyricsSyncEvent, DesktopMediaAction};
use crate::media_controls::{MediaMetadataPayload, OsMediaControlsState};
use crate::native_player::{
    DesktopPlaybackStateEvent, DesktopSpectrumFrame, NativeAudioOutputDeviceDto, NativePlayerState,
    NativeQueueTrack, NativeRepeatMode,
};
use crate::offline_cache::{
    CacheTrackRequest, MigrateOfflineCacheRequest, OfflineCacheManager, OfflineCacheSummary,
    OfflineFlushResult, OfflineMigrationReport, OfflinePlayEvent, OfflineTrackEntry,
};
use crate::remote_probe::{RemoteConnectionTestResult, probe_remote_server};
use crate::remote_upload::{RemoteUploadSummary, upload_files_to_remote};
use crate::updater::{DesktopUpdateInfo, check_desktop_update, install_desktop_update};
use crate::window_mode::{
    DesktopWindowState, DesktopWindowStateSnapshot, dispatch_media_action, enter_mini_mode,
    enter_webui_tray_mode, exit_mini_mode, open_webui_in_browser, restore_desktop_window,
    set_desktop_lyrics_locked, set_desktop_lyrics_open, set_mini_edge_hidden,
    set_mini_playlist_expanded, snap_mini_window,
};

/// 返回当前本机 daemon sidecar 的 base URL（供前端本地模式直连）。
///
/// # 参数
/// - `state`：应用内托管的 daemon 状态
///
/// # 返回值
/// - `String`：形如 `http://127.0.0.1:38123` 的基础 URL
#[tauri::command]
pub fn daemon_base_url(state: State<'_, DaemonState>) -> String {
    state.base_url()
}

/// 返回本机 daemon sidecar 的完整运行状态快照（地址、端口连通性与托管归属）。
///
/// # 参数
/// - `state`：daemon 状态容器
///
/// # 返回值
/// - `DaemonSidecarStatus`：运行态快照
#[tauri::command]
pub fn daemon_status(state: State<'_, DaemonState>) -> DaemonSidecarStatus {
    state.status()
}

/// 读取当前桌面端壳体偏好设置（如关闭窗口最小化到托盘）。
///
/// # 参数
/// - `state`：偏好状态容器
///
/// # 返回值
/// - `DesktopPrefs`：当前偏好快照
#[tauri::command]
pub fn desktop_get_prefs(state: State<'_, DesktopPrefsState>) -> DesktopPrefs {
    state.snapshot()
}

/// 更新「点击关闭按钮时最小化到系统托盘」设置并原子落盘。
///
/// # 参数
/// - `enabled`：是否启用关闭最小化到托盘
/// - `state`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：保存后的最新偏好快照
#[tauri::command]
pub fn desktop_set_close_to_tray(
    enabled: bool,
    state: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    state.set_close_to_tray(enabled)
}

/// 更新桌面主窗口驻留与 WebView 内存治理策略（4 档）并原子落盘。
///
/// 若切换离开 `idle_destroy_webview`，自动取消尚未到期的闲置销毁倒计时。
///
/// # 参数
/// - `policy`：目标内存治理策略
/// - `idle_destroy_minutes`：可选闲置销毁倒计时分钟数（夹紧至 `[1, 240]`）
/// - `close_lyrics_on_webui_mode`：可选「进入 WebUI 模式时同步关闭桌面歌词窗」开关
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：保存后的最新偏好快照
#[tauri::command]
pub fn desktop_set_window_memory_policy(
    policy: DesktopWindowMemoryPolicy,
    idle_destroy_minutes: Option<u32>,
    close_lyrics_on_webui_mode: Option<bool>,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopPrefs, String> {
    let updated =
        prefs.set_window_memory_policy(policy, idle_destroy_minutes, close_lyrics_on_webui_mode)?;
    if updated.window_memory_policy != DesktopWindowMemoryPolicy::IdleDestroyWebview {
        window_state.cancel_idle_destroy_timer();
    }
    Ok(updated)
}

/// 在系统默认浏览器中打开当前活跃 Melo 服务端的 WebUI（本地模式为 sidecar 地址，远端模式为当前 Profile 地址）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<String, String>`：已打开的 WebUI URL
#[tauri::command]
pub fn desktop_open_webui_in_browser(app: AppHandle) -> Result<String, String> {
    open_webui_in_browser(&app)
}

/// 立即切换至「纯 WebUI 省内存托盘模式」：持久化策略、保护浏览器音频播放并释放主 WebView、按需关闭歌词窗与打开浏览器。
///
/// # 参数
/// - `open_browser`：是否同步在系统默认浏览器中打开 WebUI
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `daemon`：daemon 状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照
#[tauri::command]
pub fn desktop_enter_webui_tray_mode(
    open_browser: bool,
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    daemon: State<'_, DaemonState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopPrefs, String> {
    enter_webui_tray_mode(
        &app,
        prefs.inner(),
        daemon.inner(),
        window_state.inner(),
        open_browser,
    )
}

/// 从纯 WebUI 托盘模式或已释放状态恢复桌面主窗口（按需动态重建并恢复窗口几何位置）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的最新偏好快照
#[tauri::command]
pub fn desktop_restore_desktop_window(
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopPrefs, String> {
    restore_desktop_window(&app, prefs.inner(), window_state.inner())
}

/// 由前端实时上报「当前是否正在主 WebView 中使用浏览器 `<audio>` 播放」，供 Rust 层在销毁 WebView 前保护不断播。
///
/// # 参数
/// - `active`：`outputTarget === 'browser' && isPlaying` 时为 `true`
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - 无
#[tauri::command]
pub fn desktop_set_browser_audio_active(active: bool, window_state: State<'_, DesktopWindowState>) {
    window_state.set_browser_audio_active(active);
}

/// 唤起操作系统原生文件夹选择器，用于添加本机曲库根目录。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<Option<String>, String>`：用户选中的绝对目录路径；取消选择返回 `Ok(None)`
#[tauri::command]
pub async fn desktop_pick_music_folder(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    app.dialog()
        .file()
        .set_title("选择本地音乐曲库文件夹")
        .pick_folder(move |folder| {
            let resolved = folder
                .and_then(|fp| fp.into_path().ok())
                .map(|p| p.to_string_lossy().into_owned());
            let _ = tx.send(resolved);
        });
    tauri::async_runtime::spawn_blocking(move || {
        rx.recv()
            .map_err(|_| "folder picker dialog closed unexpectedly".to_string())
    })
    .await
    .map_err(|err| format!("folder picker join error: {err}"))?
}

/// 将当前播放曲目元数据与播放状态同步至 OS 媒体控制中心（SMTC / MPRIS / Now Playing）。
///
/// # 参数
/// - `payload`：当前曲目元信息与播放进度
/// - `state`：OS 媒体控制句柄
///
/// # 返回值
/// - `Result<(), String>`：同步成功或无可用后端时返回 `Ok(())`
#[tauri::command]
pub fn desktop_update_media_metadata(
    payload: MediaMetadataPayload,
    state: State<'_, OsMediaControlsState>,
) -> Result<(), String> {
    state.update(&payload)
}

/// 显式退出 Melo 桌面应用（绕过 `close_to_tray` 拦截并优雅停止托管 sidecar）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - 无
#[tauri::command]
pub fn desktop_quit_app(app: AppHandle, prefs: State<'_, DesktopPrefsState>) {
    prefs.mark_quitting();
    app.exit(0);
}

/// 原生重载主窗口 WebView（用于从界面卡死或异常状态快速恢复）。
///
/// # 参数
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<(), String>`：触发重载成功返回 `Ok(())`
#[tauri::command]
pub fn desktop_reload_window(app: AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "main window not found".to_string())?;
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
    window.reload().map_err(|err| err.to_string())
}

/// 优雅停止托管 sidecar 后原生重启 Melo 桌面应用。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `daemon`：daemon 状态容器
///
/// # 返回值
/// - 无
#[tauri::command]
pub fn desktop_restart_app(
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    daemon: State<'_, DaemonState>,
) {
    prefs.mark_quitting();
    stop_daemon_sidecar(daemon.inner());
    app.restart();
}

/// 在系统文件管理器中打开桌面端配置目录（包含 `desktop.json`）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Result<String, String>`：打开的目录绝对路径
#[tauri::command]
pub fn desktop_open_config_dir() -> Result<String, String> {
    let prefs_file = default_prefs_path();
    let dir = prefs_file
        .parent()
        .map(std::path::Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir).map_err(|err| format!("create config dir failed: {err}"))?;
    open::that(&dir).map_err(|err| format!("open config dir failed: {err}"))?;
    Ok(dir.to_string_lossy().into_owned())
}

/// 切换桌面端数据源模式（本机独立 vs 远端自托管服务端 Profile），并按需启停本机 sidecar。
///
/// - 切到远端模式时：若本机 sidecar 由本壳托管启动，自动优雅关闭释放内存与端口；
/// - 切回本机模式时：按需拉起或复用本机 sidecar，待端口就绪后返回。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `mode`：目标连接模式
/// - `active_profile_id`：远端模式下的目标 Profile ID
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
#[tauri::command]
pub async fn desktop_set_connection_mode(
    app: AppHandle,
    mode: ConnectionMode,
    active_profile_id: Option<String>,
    prefs: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    let updated = prefs.set_connection_mode(mode, active_profile_id)?;
    let bg_app = app.clone();
    let sync_result = tauri::async_runtime::spawn_blocking(move || {
        let daemon = bg_app.state::<DaemonState>();
        sync_sidecar_for_mode(&bg_app, daemon.inner(), mode)
    })
    .await
    .map_err(|err| format!("sidecar lifecycle join error: {err}"))?;
    if let Err(err) = sync_result {
        log::warn!("sidecar sync for mode {mode:?} returned warning: {err}");
    }
    Ok(updated)
}

/// 新增或更新一个远端 Melo 服务端 Profile（含按设备缓存音质、格式与 Auto LRU 容量上限）。
///
/// # 参数
/// - `profile`：远端档案定义
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：保存后的完整偏好快照
#[tauri::command]
pub fn desktop_upsert_remote_profile(
    profile: RemoteServerProfile,
    prefs: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    prefs.upsert_remote_profile(profile)
}

/// 删除指定远端 Melo 服务端 Profile。
///
/// # 参数
/// - `profile_id`：待删除 Profile ID
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
#[tauri::command]
pub fn desktop_delete_remote_profile(
    profile_id: String,
    prefs: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    prefs.delete_remote_profile(&profile_id)
}

/// 在 Rust 原生层对远端 Melo 服务端执行三段式连通性、CORS 与鉴权诊断。
///
/// # 参数
/// - `base_url`：远端服务端基础地址（如 `http://melo.internal`）
/// - `token`：Bearer Token（免登服务可为空字符串）
/// - `webview_origin`：当前 WebView 的 `window.location.origin`（缺省回退 `tauri://localhost`）
///
/// # 返回值
/// - `RemoteConnectionTestResult`：结构化诊断结果（含延迟、版本、状态码与修复建议）
#[tauri::command]
pub async fn desktop_test_remote_connection(
    base_url: String,
    token: String,
    webview_origin: Option<String>,
) -> RemoteConnectionTestResult {
    probe_remote_server(&base_url, &token, webview_origin.as_deref()).await
}

/// 读取指定远端 Profile 的三件套离线缓存统计摘要与待补报队列条数。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `prefs`：偏好状态容器
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `OfflineCacheSummary`：缓存体积与队列统计摘要
#[tauri::command]
pub fn desktop_offline_cache_summary(
    profile_id: String,
    prefs: State<'_, DesktopPrefsState>,
    cache: State<'_, OfflineCacheManager>,
) -> OfflineCacheSummary {
    let max_bytes = prefs
        .find_profile(&profile_id)
        .map(|p| p.max_auto_cache_bytes)
        .unwrap_or(default_cache_policy().2);
    cache.summary(&profile_id, max_bytes)
}

/// 更新自动边播边存策略（指定 `profile_id` 时更新对应远端 Profile，否则更新全局默认策略）并原子落盘。
///
/// # 参数
/// - `profile_id`：可选远端 Profile ID
/// - `mode`：自动缓存策略（`auto` / `manual` / `off`）
/// - `prefs`：偏好状态容器
///
/// # 返回值
/// - `Result<DesktopPrefs, String>`：更新后的完整偏好快照
#[tauri::command]
pub fn desktop_set_auto_cache_mode(
    profile_id: Option<String>,
    mode: AutoCacheMode,
    prefs: State<'_, DesktopPrefsState>,
) -> Result<DesktopPrefs, String> {
    prefs.set_auto_cache_mode(profile_id.as_deref(), mode)
}

/// 列出指定远端 Profile 当前所有已缓存的离线曲目。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Vec<OfflineTrackEntry>`：离线曲目清单
#[tauri::command]
pub fn desktop_offline_list_tracks(
    profile_id: String,
    cache: State<'_, OfflineCacheManager>,
) -> Vec<OfflineTrackEntry> {
    cache.list_tracks(&profile_id)
}

/// 从远端服务端下载单曲三件套（音频、去重封面、歌词）并存入本地缓存池（支持自动缓存或固定离线）。
///
/// # 参数
/// - `req`：目标曲目元信息与固定标记
/// - `prefs`：偏好状态容器
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<OfflineTrackEntry, String>`：落盘后的缓存条目
#[tauri::command]
pub async fn desktop_offline_cache_track(
    req: CacheTrackRequest,
    prefs: State<'_, DesktopPrefsState>,
    cache: State<'_, OfflineCacheManager>,
) -> Result<OfflineTrackEntry, String> {
    let profile = prefs
        .find_profile(&req.profile_id)
        .ok_or_else(|| format!("remote profile not found: {}", req.profile_id))?;
    cache.cache_track_from_remote(&profile, &req).await
}

/// 切换已缓存曲目的「固定离线（Pinned）」保护状态。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `cache_key`：缓存键
/// - `pinned`：是否固定保护
/// - `prefs`：偏好状态容器
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<OfflineTrackEntry, String>`：更新后的条目
#[tauri::command]
pub fn desktop_offline_set_pinned(
    profile_id: String,
    cache_key: String,
    pinned: bool,
    prefs: State<'_, DesktopPrefsState>,
    cache: State<'_, OfflineCacheManager>,
) -> Result<OfflineTrackEntry, String> {
    let max_bytes = prefs
        .find_profile(&profile_id)
        .map(|p| p.max_auto_cache_bytes)
        .unwrap_or(default_cache_policy().2);
    cache.set_track_pinned(&profile_id, &cache_key, pinned, max_bytes)
}

/// 仅清空「自动边听边缓存区（Auto LRU）」，保留全部「固定离线区（Pinned）」曲目。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<u32, String>`：清理掉的自动缓存曲目数
#[tauri::command]
pub fn desktop_offline_clear_auto_cache(
    profile_id: String,
    cache: State<'_, OfflineCacheManager>,
) -> Result<u32, String> {
    cache.clear_auto_cache(&profile_id)
}

/// 导出离线曲目的可读明文副本（`艺人 - 歌名.<ext>` + 同干名歌词）到用户选定目录。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `cache_key`：缓存键
/// - `target_dir`：目标导出目录
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<String, String>`：导出后的音频绝对路径
#[tauri::command]
pub fn desktop_offline_export_track(
    profile_id: String,
    cache_key: String,
    target_dir: String,
    cache: State<'_, OfflineCacheManager>,
) -> Result<String, String> {
    cache.export_readable_copy(&profile_id, &cache_key, &PathBuf::from(target_dir))
}

/// 显式将远端离线缓存按结构化目录迁移到本地音乐曲库目录（支持复制 / 硬链接 / 移动，以及可选联网优先拉取原档无损）。
///
/// # 参数
/// - `req`：迁移范围、方式、目标本地目录与原档优先标记
/// - `prefs`：偏好状态容器（用于解析远端 Profile 连接信息）
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<OfflineMigrationReport, String>`：迁移汇总报告（含无损/转码计数、字节数与错误列表）
#[tauri::command]
pub async fn desktop_migrate_offline_cache_to_local(
    req: MigrateOfflineCacheRequest,
    prefs: State<'_, DesktopPrefsState>,
    cache: State<'_, OfflineCacheManager>,
) -> Result<OfflineMigrationReport, String> {
    let profiles = prefs.snapshot().remote_profiles;
    cache
        .migrate_cache_to_local_with_profiles(&req, &profiles)
        .await
}

/// 在系统文件管理器中显示离线缓存曲目所在目录。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `cache_key`：缓存键
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<(), String>`：打开成功返回 `Ok(())`
#[tauri::command]
pub fn desktop_offline_reveal_track(
    profile_id: String,
    cache_key: String,
    cache: State<'_, OfflineCacheManager>,
) -> Result<(), String> {
    cache.reveal_track_in_file_manager(&profile_id, &cache_key)
}

/// 将离线听歌事件追加记账到本地队列（自动分配 UUID `client_event_id`）。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `event`：离线播放事件详情
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<u32, String>`：入队后当前待补报条数
#[tauri::command]
pub fn desktop_offline_enqueue_play_event(
    profile_id: String,
    event: OfflinePlayEvent,
    cache: State<'_, OfflineCacheManager>,
) -> Result<u32, String> {
    cache.enqueue_play_event(&profile_id, event)
}

/// 重连后批量幂等补报指定 Profile 的待同步离线播放事件。
///
/// # 参数
/// - `profile_id`：远端 Profile ID
/// - `prefs`：偏好状态容器
/// - `cache`：离线缓存管理器
///
/// # 返回值
/// - `Result<OfflineFlushResult, String>`：补报汇总结果
#[tauri::command]
pub async fn desktop_offline_flush_play_events(
    profile_id: String,
    prefs: State<'_, DesktopPrefsState>,
    cache: State<'_, OfflineCacheManager>,
) -> Result<OfflineFlushResult, String> {
    let profile = prefs
        .find_profile(&profile_id)
        .ok_or_else(|| format!("remote profile not found: {profile_id}"))?;
    cache.flush_play_events(&profile).await
}

/// 静默检查 Tauri 桌面端新版本（支持可选镜像前缀）。
///
/// # 参数
/// - `mirror_prefix`：可选镜像前缀
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<DesktopUpdateInfo, String>`：更新检查结果
#[tauri::command]
pub async fn desktop_check_update(
    mirror_prefix: Option<String>,
    app: AppHandle,
) -> Result<DesktopUpdateInfo, String> {
    check_desktop_update(&app, mirror_prefix.as_deref()).await
}

/// 一键下载、校验 Ed25519 签名、安装桌面端更新并重启应用。
///
/// # 参数
/// - `mirror_prefix`：可选镜像前缀
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<bool, String>`：触发更新返回 `Ok(true)`，无更新返回 `Ok(false)`
#[tauri::command]
pub async fn desktop_install_update(
    mirror_prefix: Option<String>,
    app: AppHandle,
) -> Result<bool, String> {
    install_desktop_update(&app, mirror_prefix.as_deref()).await
}

/// 读取桌面主窗迷你态与独立桌面歌词窗口当前状态快照。
///
/// # 参数
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `DesktopWindowStateSnapshot`：当前窗口状态
#[tauri::command]
pub fn desktop_window_state(
    window_state: State<'_, DesktopWindowState>,
) -> DesktopWindowStateSnapshot {
    window_state.snapshot()
}

/// 将主窗口单 WebView 原地切换为 `340×68` 无边框置顶迷你胶囊。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：切换后的状态
#[tauri::command]
pub fn desktop_enter_mini_mode(
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    enter_mini_mode(&app, prefs.inner(), window_state.inner())
}

/// 从迷你胶囊一键还原完整主窗口。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：还原后的状态
#[tauri::command]
pub fn desktop_exit_mini_mode(
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    exit_mini_mode(&app, prefs.inner(), window_state.inner())
}

/// 迷你模式下原地向下撑高（`340×360`）或收起（`340×68`）播放列表。
///
/// # 参数
/// - `expanded`：是否展开播放列表
/// - `app`：Tauri 应用句柄
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
#[tauri::command]
pub fn desktop_set_mini_playlist_expanded(
    expanded: bool,
    app: AppHandle,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    set_mini_playlist_expanded(&app, window_state.inner(), expanded)
}

/// 迷你胶囊拖拽结束后触发边缘磁吸对齐并持久化坐标。
///
/// # 参数
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<WindowPosition, String>`：对齐后的最终坐标
#[tauri::command]
pub fn desktop_snap_mini_window(
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<WindowPosition, String> {
    snap_mini_window(&app, prefs.inner(), window_state.inner())
}

/// 切换迷你胶囊贴靠屏幕右边缘时的自动隐藏（露出窄条）与滑出展开态。
///
/// # 参数
/// - `hidden`：`true` 收起至屏幕右边缘窄条；`false` 展开回完整胶囊
/// - `app`：Tauri 应用句柄
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态快照
#[tauri::command]
pub fn desktop_set_mini_edge_hidden(
    hidden: bool,
    app: AppHandle,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    set_mini_edge_hidden(&app, window_state.inner(), hidden)
}

/// 按需打开或关闭独立透明桌面悬浮歌词 WebView 窗口（关闭即销毁释放内存）。
///
/// # 参数
/// - `open`：是否开启
/// - `app`：Tauri 应用句柄
/// - `prefs`：偏好状态容器
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
#[tauri::command]
pub fn desktop_set_desktop_lyrics_open(
    open: bool,
    app: AppHandle,
    prefs: State<'_, DesktopPrefsState>,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    set_desktop_lyrics_open(&app, prefs.inner(), window_state.inner(), open)
}

/// 切换独立桌面悬浮歌词窗口的鼠标穿透锁定状态（Click-through）。
///
/// # 参数
/// - `locked`：是否锁定穿透
/// - `app`：Tauri 应用句柄
/// - `window_state`：窗口模式状态容器
///
/// # 返回值
/// - `Result<DesktopWindowStateSnapshot, String>`：最新窗口状态
#[tauri::command]
pub fn desktop_set_desktop_lyrics_locked(
    locked: bool,
    app: AppHandle,
    window_state: State<'_, DesktopWindowState>,
) -> Result<DesktopWindowStateSnapshot, String> {
    set_desktop_lyrics_locked(&app, window_state.inner(), locked)
}

/// 由主窗口向独立桌面歌词窗口广播实时歌词行与播放状态。
///
/// # 参数
/// - `payload`：当前实时歌词快照
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<(), String>`：广播结果
#[tauri::command]
pub fn desktop_sync_lyrics_overlay(
    payload: DesktopLyricsSyncEvent,
    app: AppHandle,
) -> Result<(), String> {
    payload
        .emit(&app)
        .map_err(|err| format!("emit lyrics sync event failed: {err}"))
}

/// 从桌面歌词窗口等次级视图派发播控动作（优先直连 Rust 原生播放队列；否则主窗存在时发往前端，无主窗时转发至活跃服务端）。
///
/// # 参数
/// - `action`：目标播控动作
/// - `app`：Tauri 应用句柄
///
/// # 返回值
/// - `Result<(), String>`：派发结果
#[tauri::command]
pub fn desktop_emit_media_action(action: DesktopMediaAction, app: AppHandle) -> Result<(), String> {
    dispatch_media_action(&app, action);
    Ok(())
}

/// 替换桌面端内嵌原生播放队列并从指定索引开始播放（支持本地路径直读与远端 HTTP Progressive 边下边播）。
#[tauri::command]
pub fn desktop_player_play_queue(
    tracks: Vec<NativeQueueTrack>,
    start_index: u32,
    initial_position_seconds: Option<f64>,
    repeat_mode: Option<NativeRepeatMode>,
    volume: Option<u8>,
    muted: Option<bool>,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.play_queue(
        tracks,
        start_index,
        initial_position_seconds,
        repeat_mode,
        volume,
        muted,
    )
}

/// 在不中断当前曲目播放的前提下更新桌面端内嵌播放队列。
#[tauri::command]
pub fn desktop_player_update_queue(
    tracks: Vec<NativeQueueTrack>,
    current_index: i32,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.update_queue(tracks, current_index)
}

/// 切换桌面端内嵌播放器播放/暂停状态。
#[tauri::command]
pub fn desktop_player_toggle_play(
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.toggle_play()
}

/// 恢复或开始桌面端内嵌播放器播放。
#[tauri::command]
pub fn desktop_player_play(
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.play()
}

/// 暂停桌面端内嵌播放器并保留进度断点。
#[tauri::command]
pub fn desktop_player_pause(
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.pause()
}

/// 停止桌面端内嵌播放器并释放声卡；`release_owner` 为 `true` 时交还媒体键归属权。
#[tauri::command]
pub fn desktop_player_stop(
    release_owner: Option<bool>,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.stop(release_owner.unwrap_or(false))
}

/// 在桌面端内嵌播放队列中切至下一首。
#[tauri::command]
pub fn desktop_player_next(
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.next()
}

/// 在桌面端内嵌播放队列中切至上一首（播超 4 秒优先回本曲开头）。
#[tauri::command]
pub fn desktop_player_previous(
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.previous()
}

/// 跳转到目标秒数（活跃会话执行解码器精准 Seek）。
#[tauri::command]
pub fn desktop_player_seek(
    position_seconds: f64,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.seek(position_seconds)
}

/// 更新桌面端内嵌播放器音量（`0..=100`）。
#[tauri::command]
pub fn desktop_player_set_volume(
    volume: u8,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.set_volume(volume)
}

/// 更新桌面端内嵌播放器静音状态。
#[tauri::command]
pub fn desktop_player_set_mute(
    muted: bool,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.set_mute(muted)
}

/// 更新桌面端内嵌播放器循环/随机模式。
#[tauri::command]
pub fn desktop_player_set_repeat(
    repeat_mode: NativeRepeatMode,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.set_repeat(repeat_mode)
}

/// 切换桌面端内嵌播放器的本机输出声卡（`None` 或空字符串恢复系统默认）。
#[tauri::command]
pub fn desktop_player_set_device(
    device: Option<String>,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.set_device(device)
}

/// 切换桌面端内嵌播放器的独占 / Bit-Perfect 输出偏好。
#[tauri::command]
pub fn desktop_player_set_exclusive(
    enabled: bool,
    state: State<'_, NativePlayerState>,
) -> Result<DesktopPlaybackStateEvent, String> {
    state.set_exclusive(enabled)
}

/// 读取桌面端内嵌播放器当前完整状态快照。
#[tauri::command]
pub fn desktop_player_status(state: State<'_, NativePlayerState>) -> DesktopPlaybackStateEvent {
    state.status()
}

/// 枚举当前主机所有可用音频输出设备（由进程内 `melo-audio-engine` 直接探测）。
#[tauri::command]
pub fn desktop_player_list_devices(
    state: State<'_, NativePlayerState>,
) -> Vec<NativeAudioOutputDeviceDto> {
    state.list_devices()
}

/// 订阅桌面端内嵌原生音频引擎的实时 FFT 频谱流（经 Tauri `Channel` 低延迟推送）。
///
/// 仅在前端存在可见可视化订阅且引擎处于播放态时运行 FFT 计算；暂停/停止或取消订阅即零 CPU 休眠/退出。
///
/// # 参数
/// - `channel`：前端传入的 Tauri `Channel<DesktopSpectrumFrame>`
/// - `state`：桌面端内嵌原生播放器状态
///
/// # 返回值
/// - `Result<(), String>`：订阅启动结果
#[tauri::command]
pub fn desktop_subscribe_spectrum(
    channel: tauri::ipc::Channel<DesktopSpectrumFrame>,
    state: State<'_, NativePlayerState>,
) -> Result<(), String> {
    state.subscribe_spectrum(channel)
}

/// 显式开关原生频谱推帧（页面隐藏、可视化卸载或切离原生通道时传 `false` 立即停推并释放抽头）。
///
/// # 参数
/// - `active`：目标激活态（`false` 立即停止并清理推送线程）
/// - `state`：桌面端内嵌原生播放器状态
///
/// # 返回值
/// - `Result<(), String>`：始终返回 `Ok(())`
#[tauri::command]
pub fn desktop_set_spectrum_active(
    active: bool,
    state: State<'_, NativePlayerState>,
) -> Result<(), String> {
    state.set_spectrum_active(active);
    Ok(())
}

/// 批量递归展开并将桌面拖放的本地音频文件流式上传到远端 Melo 服务端曲库。
///
/// # 参数
/// - `paths`：拖放文件或文件夹路径列表
/// - `base_url`：远端 Melo 服务端基础 URL
/// - `token`：Bearer Token（免登服务传空字符串）
///
/// # 返回值
/// - `Result<RemoteUploadSummary, String>`：上传汇总（成功/跳过/失败数、曲目 ID 与错误摘要）
#[tauri::command]
pub async fn desktop_upload_files_to_remote(
    paths: Vec<String>,
    base_url: String,
    token: String,
) -> Result<RemoteUploadSummary, String> {
    upload_files_to_remote(paths, base_url, token).await
}

/// 枚举本机操作系统已安装的字体家族名称（纯 Rust `fontdb` 跨平台扫描，去重排序）。
///
/// # 参数
/// - 无
///
/// # 返回值
/// - `Result<Vec<String>, String>`：去重排序后的系统字体家族名列表
#[tauri::command]
pub async fn desktop_list_system_fonts() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        let mut families = std::collections::BTreeSet::new();
        for face in db.faces() {
            for (family_name, _lang) in &face.families {
                let trimmed = family_name.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('.') {
                    families.insert(trimmed.to_string());
                }
            }
        }
        families.into_iter().collect::<Vec<_>>()
    })
    .await
    .map_err(|err| format!("list system fonts join failed: {err}"))
}
