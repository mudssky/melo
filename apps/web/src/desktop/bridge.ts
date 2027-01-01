import { Channel } from '@tauri-apps/api/core'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { isTauriDesktop } from '../api/client'
import {
  type AutoCacheMode,
  type CacheTrackRequest_Deserialize,
  type ConnectionMode,
  commands,
  type DaemonSidecarStatus,
  type DesktopFilesDroppedEvent,
  type DesktopLyricsLockEvent,
  type DesktopLyricsStateEvent,
  type DesktopLyricsSyncEvent_Deserialize,
  type DesktopLyricsSyncEvent_Serialize,
  type DesktopLyricWord,
  type DesktopMediaAction,
  type DesktopMediaActionEvent,
  type DesktopPlaybackStateEvent_Serialize,
  type DesktopPrefs_Serialize,
  type DesktopSpectrumFrame,
  type DesktopTrayAction,
  type DesktopTrayActionEvent,
  type DesktopUpdateInfo,
  type DesktopWindowMemoryPolicy,
  type DesktopWindowModeEvent,
  type DesktopWindowStateSnapshot,
  events,
  type MediaMetadataPayload_Deserialize,
  type MigrateOfflineCacheRequest_Deserialize,
  type NativeAudioEngineStatusDto_Serialize,
  type NativeAudioOutputDeviceDto,
  type NativeQueueTrack_Deserialize,
  type NativeRepeatMode,
  type OfflineCacheFormat,
  type OfflineCacheQuality,
  type OfflineCacheSummary,
  type OfflineFlushResult,
  type OfflineMigrationMode,
  type OfflineMigrationReport,
  type OfflineMigrationScope,
  type OfflinePlayEvent_Deserialize,
  type OfflineTrackEntry_Serialize,
  type RemoteConnectionTestResult_Serialize,
  type RemoteServerProfile_Deserialize,
  type RemoteServerProfile_Serialize,
  type RemoteUploadSummary,
} from './bindings'

export type {
  AutoCacheMode,
  ConnectionMode,
  DaemonSidecarStatus,
  DesktopFilesDroppedEvent,
  DesktopLyricsLockEvent,
  DesktopLyricsStateEvent,
  DesktopLyricWord,
  DesktopMediaAction,
  DesktopMediaActionEvent,
  DesktopSpectrumFrame,
  DesktopTrayAction,
  DesktopTrayActionEvent,
  DesktopUpdateInfo,
  DesktopWindowMemoryPolicy,
  DesktopWindowModeEvent,
  DesktopWindowStateSnapshot,
  NativeAudioOutputDeviceDto,
  NativeRepeatMode,
  OfflineCacheFormat,
  OfflineCacheQuality,
  OfflineCacheSummary,
  OfflineFlushResult,
  OfflineMigrationMode,
  OfflineMigrationReport,
  OfflineMigrationScope,
  RemoteUploadSummary,
}
export type DesktopLyricsSyncEvent = DesktopLyricsSyncEvent_Serialize
export type DesktopLyricsSyncPayload = DesktopLyricsSyncEvent_Deserialize
export type DesktopPlaybackStateEvent = DesktopPlaybackStateEvent_Serialize
export type NativeAudioEngineStatus = NativeAudioEngineStatusDto_Serialize
export type NativeQueueTrackInput = NativeQueueTrack_Deserialize
export type DesktopPrefs = DesktopPrefs_Serialize
export type MediaMetadataPayload = MediaMetadataPayload_Deserialize
export type MigrateOfflineCacheRequest = MigrateOfflineCacheRequest_Deserialize
export type RemoteServerProfile = RemoteServerProfile_Serialize
export type RemoteServerProfileInput = RemoteServerProfile_Deserialize
export type CacheTrackRequest = CacheTrackRequest_Deserialize
export type OfflineTrackEntry = OfflineTrackEntry_Serialize
export type OfflinePlayEventInput = OfflinePlayEvent_Deserialize
export type RemoteConnectionTestResult = RemoteConnectionTestResult_Serialize

/**
 * 读取桌面壳托管的本机 daemon base URL（浏览器环境下返回 `null`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<string | null>`：Tauri 桌面端返回本机 daemon URL，Web 浏览器返回 `null`
 */
export async function getDesktopDaemonBaseUrl(): Promise<string | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.daemonBaseUrl()
  } catch {
    return null
  }
}

/**
 * 读取本机 daemon sidecar 运行状态快照（浏览器环境下返回 `null`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<DaemonSidecarStatus | null>`：状态快照
 */
export async function getDesktopDaemonStatus(): Promise<DaemonSidecarStatus | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.daemonStatus()
  } catch {
    return null
  }
}

/**
 * 读取桌面壳持久化偏好（关闭最小化到托盘等）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<DesktopPrefs | null>`：桌面端偏好；非桌面端返回 `null`
 */
export async function getDesktopPrefs(): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.desktopGetPrefs()
  } catch {
    return null
  }
}

/**
 * 更新「点击关闭按钮时最小化到系统托盘」设置。
 *
 * # 参数
 * - `enabled`：是否启用关闭最小化到托盘
 *
 * # 返回值
 * - `Promise<DesktopPrefs | null>`：保存后的最新偏好
 */
export async function setDesktopCloseToTray(
  enabled: boolean,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetCloseToTray(enabled)
}

/**
 * 更新桌面端 4 档窗口与 WebView 内存治理策略并原子落盘。
 *
 * # 参数
 * - `policy`：目标内存策略（`hide_to_tray` / `idle_destroy_webview` / `destroy_on_close` / `webui_tray_only`）
 * - `options`：可选闲置销毁分钟数（`[1, 240]`）与「进入 WebUI 模式时同步关闭桌面歌词窗」开关
 *
 * # 返回值
 * - `Promise<DesktopPrefs | null>`：更新后的完整桌面偏好快照；非桌面端返回 `null`
 */
export async function setDesktopWindowMemoryPolicy(
  policy: DesktopWindowMemoryPolicy,
  options?: {
    idleDestroyMinutes?: number | null
    closeLyricsOnWebuiMode?: boolean | null
  },
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetWindowMemoryPolicy(
    policy,
    options?.idleDestroyMinutes ?? null,
    options?.closeLyricsOnWebuiMode ?? null,
  )
}

/**
 * 在系统默认浏览器中打开当前活跃服务端的 Melo WebUI（本地模式为 sidecar 地址，远端模式为激活 Profile 地址）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<string | null>`：已打开的 WebUI URL；非桌面端返回 `null`
 */
export async function openDesktopWebuiInBrowser(): Promise<string | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOpenWebuiInBrowser()
}

/**
 * 一键切换至「纯 WebUI 省内存托盘模式」（销毁主 WebView 释放内存，并可选立即在浏览器打开 WebUI）。
 *
 * # 参数
 * - `openBrowser`：是否同步在系统浏览器打开 WebUI（默认 `true`）
 *
 * # 返回值
 * - `Promise<DesktopPrefs | null>`：更新后的完整偏好快照；非桌面端返回 `null`
 */
export async function enterDesktopWebuiTrayMode(
  openBrowser = true,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopEnterWebuiTrayMode(openBrowser)
}

/**
 * 从纯 WebUI 省内存模式或已释放态恢复桌面主窗口（按需动态重建并恢复窗口几何）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<DesktopPrefs | null>`：更新后的完整偏好快照；非桌面端返回 `null`
 */
export async function restoreDesktopWindow(): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopRestoreDesktopWindow()
}

/**
 * 向 Rust 桌面壳实时上报「主 WebView 内浏览器 `<audio>` 是否正在活跃播歌」，
 * 防止在浏览器出声模式下销毁主 WebView 导致播放中断。
 *
 * # 参数
 * - `active`：当前是否正在使用浏览器 `<audio>` 播放
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function setDesktopBrowserAudioActive(
  active: boolean,
): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await commands.desktopSetBrowserAudioActive(active)
  } catch {
    // 窗口销毁或无头环境静默忽略
  }
}

/**
 * 唤起操作系统原生文件夹选择器，用于添加本机音乐曲库根目录。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<string | null>`：选中的绝对路径；取消选择或非桌面端返回 `null`
 */
export async function pickDesktopMusicFolder(): Promise<string | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPickMusicFolder()
}

/**
 * 同步当前曲目元数据与播放进度到系统媒体中心（SMTC / MPRIS / Now Playing）。
 *
 * # 参数
 * - `payload`：当前曲目与播放状态
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function syncDesktopMediaMetadata(
  payload: MediaMetadataPayload,
): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await commands.desktopUpdateMediaMetadata(payload)
  } catch {
    // 无头环境或系统媒体中心暂不可用时静默忽略
  }
}

/**
 * 显式退出桌面端应用（绕过最小化到托盘拦截）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function quitDesktopApp(): Promise<void> {
  if (!isTauriDesktop()) return
  await commands.desktopQuitApp()
}

/** 原生重载桌面主窗口 WebView（从白屏或卡死状态快速恢复）。 */
export async function reloadDesktopWindow(): Promise<void> {
  if (!isTauriDesktop()) {
    if (typeof window !== 'undefined') window.location.reload()
    return
  }
  try {
    await commands.desktopReloadWindow()
  } catch {
    if (typeof window !== 'undefined') window.location.reload()
  }
}

/** 优雅停止本机托管 sidecar 后重启 Melo 桌面应用。 */
export async function restartDesktopApp(): Promise<void> {
  if (!isTauriDesktop()) return
  await commands.desktopRestartApp()
}

/** 在系统文件管理器中打开桌面端配置目录（含 `desktop.json`）。 */
export async function openDesktopConfigDir(): Promise<string | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOpenConfigDir()
}

/** 切换桌面端数据源模式（本机独立 vs 远端 Profile）。 */
export async function setDesktopConnectionMode(
  mode: ConnectionMode,
  activeProfileId: string | null,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetConnectionMode(mode, activeProfileId)
}

/** 新增或更新一个远端 Melo 服务端 Profile。 */
export async function upsertDesktopRemoteProfile(
  profile: RemoteServerProfileInput,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopUpsertRemoteProfile(profile)
}

/** 删除指定远端 Melo 服务端 Profile。 */
export async function deleteDesktopRemoteProfile(
  profileId: string,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopDeleteRemoteProfile(profileId)
}

/**
 * 在 Rust 原生层对远端 Melo 服务端执行三段式连通性、CORS 与鉴权诊断。
 *
 * # 参数
 * - `baseUrl`：远端服务端基础地址（如 `http://melo.internal`）
 * - `token`：Bearer Token（免登服务传空字符串）
 * - `webviewOrigin`：可选 WebView Origin（默认自动取 `window.location.origin`）
 *
 * # 返回值
 * - `Promise<RemoteConnectionTestResult | null>`：结构化诊断结果；非桌面端返回 `null`
 */
export async function testDesktopRemoteConnection(
  baseUrl: string,
  token: string,
  webviewOrigin?: string | null,
): Promise<RemoteConnectionTestResult | null> {
  if (!isTauriDesktop()) return null
  const resolvedOrigin =
    webviewOrigin !== undefined
      ? webviewOrigin
      : typeof window !== 'undefined'
        ? window.location.origin
        : null
  return await commands.desktopTestRemoteConnection(
    baseUrl,
    token,
    resolvedOrigin,
  )
}

/**
 * 远端模式下递归展开并将桌面拖放的音频文件流式上传到远端 Melo 服务端曲库。
 *
 * # 参数
 * - `paths`：拖放文件或文件夹绝对路径列表
 * - `baseUrl`：远端服务端基础 URL
 * - `token`：Bearer Token（免登服务传空字符串）
 *
 * # 返回值
 * - `Promise<RemoteUploadSummary | null>`：上传汇总结果；非桌面端返回 `null`
 */
export async function uploadDesktopFilesToRemote(
  paths: string[],
  baseUrl: string,
  token: string,
): Promise<RemoteUploadSummary | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopUploadFilesToRemote(paths, baseUrl, token)
}

/** 获取指定远端 Profile 的离线缓存池统计摘要。 */
export async function getDesktopOfflineCacheSummary(
  profileId: string,
): Promise<OfflineCacheSummary | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOfflineCacheSummary(profileId)
}

/** 更新远端 Profile（或全局默认）的自动边播边存策略（`auto` / `manual` / `off`）。 */
export async function setDesktopAutoCacheMode(
  profileId: string | null,
  mode: AutoCacheMode,
): Promise<DesktopPrefs | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetAutoCacheMode(profileId, mode)
}

/** 列出指定远端 Profile 已缓存的离线曲目列表。 */
export async function listDesktopOfflineTracks(
  profileId: string,
): Promise<OfflineTrackEntry[]> {
  if (!isTauriDesktop()) return []
  return await commands.desktopOfflineListTracks(profileId)
}

/** 显式从远端拉取单曲三件套写入离线缓存池（支持立即固定离线 Pinned）。 */
export async function cacheDesktopOfflineTrack(
  req: CacheTrackRequest,
): Promise<OfflineTrackEntry | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOfflineCacheTrack(req)
}

/** 切换离线曲目的固定保护（Pinned）状态。 */
export async function setDesktopOfflinePinned(
  profileId: string,
  cacheKey: string,
  pinned: boolean,
): Promise<OfflineTrackEntry | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOfflineSetPinned(profileId, cacheKey, pinned)
}

/** 显式将远端离线缓存（Pinned 或全部）迁移到本地音乐曲库目录。 */
export async function migrateDesktopOfflineCacheToLocal(
  req: MigrateOfflineCacheRequest,
): Promise<OfflineMigrationReport | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopMigrateOfflineCacheToLocal(req)
}

/** 清空自动边听边缓存池（保留全部固定离线曲目）。 */
export async function clearDesktopAutoCache(
  profileId: string,
): Promise<number> {
  if (!isTauriDesktop()) return 0
  return await commands.desktopOfflineClearAutoCache(profileId)
}

/** 将离线缓存曲目导出为可读明文副本（`艺人 - 歌名.<ext>` + 歌词）。 */
export async function exportDesktopOfflineTrack(
  profileId: string,
  cacheKey: string,
  targetDir: string,
): Promise<string | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOfflineExportTrack(
    profileId,
    cacheKey,
    targetDir,
  )
}

/** 在操作系统文件管理器中显示离线缓存曲目所在目录。 */
export async function revealDesktopOfflineTrack(
  profileId: string,
  cacheKey: string,
): Promise<void> {
  if (!isTauriDesktop()) return
  await commands.desktopOfflineRevealTrack(profileId, cacheKey)
}

/** 批量幂等补报指定 Profile 的离线听歌记录。 */
export async function flushDesktopOfflinePlayEvents(
  profileId: string,
): Promise<OfflineFlushResult | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopOfflineFlushPlayEvents(profileId)
}

/** 静默检查桌面端新版本（不弹窗打断听歌）。 */
export async function checkDesktopUpdate(
  mirrorPrefix?: string | null,
): Promise<DesktopUpdateInfo | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopCheckUpdate(mirrorPrefix ?? null)
}

/** 下载、验证 Ed25519 签名、安装桌面端更新并重启应用。 */
export async function installDesktopUpdate(
  mirrorPrefix?: string | null,
): Promise<boolean> {
  if (!isTauriDesktop()) return false
  return await commands.desktopInstallUpdate(mirrorPrefix ?? null)
}

/** 读取桌面主窗迷你态与独立桌面歌词窗口当前状态快照（Web 环境返回 `null`）。 */
export async function getDesktopWindowState(): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.desktopWindowState()
  } catch {
    return null
  }
}

/** 主窗口单 WebView 原地切换为 `340×68` 无边框置顶迷你胶囊。 */
export async function enterDesktopMiniMode(): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopEnterMiniMode()
}

/** 从迷你胶囊一键还原完整主窗口。 */
export async function exitDesktopMiniMode(): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopExitMiniMode()
}

/** 迷你模式下原地纵向撑高或收起播放列表。 */
export async function setDesktopMiniPlaylistExpanded(
  expanded: boolean,
): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetMiniPlaylistExpanded(expanded)
}

/** 迷你胶囊拖拽结束后触发边缘磁吸对齐并保存坐标。 */
export async function snapDesktopMiniWindow(): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await commands.desktopSnapMiniWindow()
  } catch {
    // 忽略无头或窗口不可用异常
  }
}

/** 切换迷你胶囊贴靠屏幕右边缘时的自动隐藏（露出窄条）与滑出展开态。 */
export async function setDesktopMiniEdgeHidden(
  hidden: boolean,
): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.desktopSetMiniEdgeHidden(hidden)
  } catch {
    return null
  }
}

/** 检测当前是否运行在 macOS 桌面端（用于区分左上角红绿灯安全区与 Win/Linux 右上角自绘窗控）。 */
export function isMacDesktop(): boolean {
  if (!isTauriDesktop() || typeof navigator === 'undefined') return false
  const ua = `${navigator.platform ?? ''} ${navigator.userAgent ?? ''}`
  return /mac/i.test(ua)
}

const INTERACTIVE_DRAG_SELECTOR =
  'button, a, input, textarea, select, option, [role="button"], [data-no-drag="true"]'

/** 判断事件目标是否落在交互控件内（用于过滤标题栏与透明悬浮窗的原生拖拽）。 */
export function isInteractiveDragTarget(target: EventTarget | null): boolean {
  if (typeof Element === 'undefined' || !(target instanceof Element)) {
    return false
  }
  return Boolean(target.closest(INTERACTIVE_DRAG_SELECTOR))
}

/**
 * 触发当前 Tauri 窗口原生拖拽（比纯 `data-tauri-drag-region` 更稳健，支持穿透文字节点拖拽）。
 */
export async function startDesktopWindowDrag(event?: {
  button?: number
  detail?: number
  target?: EventTarget | null
}): Promise<void> {
  if (!isTauriDesktop()) return
  if (event) {
    if (event.button !== undefined && event.button !== 0) return
    if (event.detail !== undefined && event.detail >= 2) return
    if (isInteractiveDragTarget(event.target ?? null)) return
  }
  try {
    await getCurrentWindow().startDragging()
  } catch {
    // 非桌面或权限受限时静默忽略
  }
}

/**
 * 为指定 DOM 节点绑定桌面端原生窗口拖拽（及可选双击最大化）监听器。
 *
 * # 参数
 * - `el`：待绑定的容器元素
 * - `options`：是否启用、是否支持双击最大化、按下前的自定义清理回调
 *
 * # 返回值
 * - `() => void`：解绑清理函数
 */
export function attachDesktopDragRegion(
  el: HTMLElement | null,
  options?: {
    enabled?: boolean
    doubleClickMaximize?: boolean
    onDragStart?: () => void
  },
): () => void {
  if (!el || options?.enabled === false) return () => {}
  const handleMouseDown = (e: MouseEvent) => {
    if (e.button !== 0 || e.detail >= 2 || isInteractiveDragTarget(e.target)) {
      return
    }
    options?.onDragStart?.()
    void startDesktopWindowDrag(e)
  }
  const handleDoubleClick = (e: MouseEvent) => {
    if (!options?.doubleClickMaximize || isInteractiveDragTarget(e.target)) {
      return
    }
    void toggleMaximizeDesktopWindow()
  }
  el.addEventListener('mousedown', handleMouseDown)
  if (options?.doubleClickMaximize) {
    el.addEventListener('dblclick', handleDoubleClick)
  }
  return () => {
    el.removeEventListener('mousedown', handleMouseDown)
    if (options?.doubleClickMaximize) {
      el.removeEventListener('dblclick', handleDoubleClick)
    }
  }
}

/** 最小化当前桌面窗口（Win/Linux 自绘顶栏窗控）。 */
export async function minimizeDesktopWindow(): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await getCurrentWindow().minimize()
  } catch {
    // 静默忽略
  }
}

/** 切换当前桌面窗口最大化/还原态（支持自绘顶栏按钮与双击标题栏）。 */
export async function toggleMaximizeDesktopWindow(): Promise<boolean> {
  if (!isTauriDesktop()) return false
  try {
    const win = getCurrentWindow()
    await win.toggleMaximize()
    return await win.isMaximized()
  } catch {
    return false
  }
}

/** 查询当前桌面窗口是否处于最大化状态。 */
export async function isDesktopWindowMaximized(): Promise<boolean> {
  if (!isTauriDesktop()) return false
  try {
    return await getCurrentWindow().isMaximized()
  } catch {
    return false
  }
}

/** 请求关闭当前桌面主窗口（受 close_to_tray 与内存策略护栏接管）。 */
export async function closeDesktopWindow(): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await getCurrentWindow().close()
  } catch {
    // 静默忽略
  }
}

/** 按需打开或关闭独立透明桌面悬浮歌词窗口（关闭即销毁）。 */
export async function setDesktopLyricsOpen(
  open: boolean,
): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetDesktopLyricsOpen(open)
}

/** 切换独立桌面悬浮歌词的鼠标穿透锁定状态（Click-through）。 */
export async function setDesktopLyricsLocked(
  locked: boolean,
): Promise<DesktopWindowStateSnapshot | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopSetDesktopLyricsLocked(locked)
}

/** 由主窗口向独立桌面歌词窗口推送实时歌词快照。 */
export async function syncDesktopLyricsOverlay(
  payload: DesktopLyricsSyncPayload,
): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await commands.desktopSyncLyricsOverlay(payload)
  } catch {
    // 静默忽略
  }
}

/** 从桌面歌词窗口向主窗口派发播控动作。 */
export async function emitDesktopMediaAction(
  action: DesktopMediaAction,
): Promise<void> {
  if (!isTauriDesktop()) return
  await commands.desktopEmitMediaAction(action)
}

/** 订阅主窗 ↔ 迷你模式切换事件。 */
export async function subscribeDesktopWindowMode(
  handler: (payload: DesktopWindowModeEvent) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopWindowModeEvent.listen((event) => {
    handler(event.payload)
  })
}

/** 订阅独立桌面歌词窗口的实时歌词同步事件。 */
export async function subscribeDesktopLyricsSync(
  handler: (payload: DesktopLyricsSyncEvent) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopLyricsSyncEvent.listen((event) => {
    handler(event.payload)
  })
}

/** 订阅独立桌面歌词窗口的鼠标穿透锁定状态同步事件。 */
export async function subscribeDesktopLyricsLock(
  handler: (locked: boolean) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopLyricsLockEvent.listen((event) => {
    handler(event.payload.locked)
  })
}

/** 订阅独立桌面歌词窗口的开关与穿透锁定统一状态变化事件。 */
export async function subscribeDesktopLyricsState(
  handler: (state: DesktopLyricsStateEvent) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopLyricsStateEvent.listen((event) => {
    handler(event.payload)
  })
}

/**
 * 订阅来自系统托盘、全局媒体键与 OS 媒体中心的播控动作。
 *
 * # 参数
 * - `handler`：播控动作回调
 *
 * # 返回值
 * - `Promise<() => void>`：取消订阅函数
 */
export async function subscribeDesktopMediaActions(
  handler: (action: DesktopMediaAction) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopMediaActionEvent.listen((event) => {
    handler(event.payload.action)
  })
}

/** 订阅来自系统托盘二级菜单的运维动作（如检查更新、打开设置与连接诊断）。 */
export async function subscribeDesktopTrayActions(
  handler: (action: DesktopTrayAction) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopTrayActionEvent.listen((event) => {
    handler(event.payload.action)
  })
}

/**
 * 订阅拖入桌面主窗口的本地音频文件/目录路径事件。
 *
 * # 参数
 * - `handler`：路径数组回调
 *
 * # 返回值
 * - `Promise<() => void>`：取消订阅函数
 */
export async function subscribeDesktopFilesDropped(
  handler: (paths: string[]) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopFilesDroppedEvent.listen((event) => {
    if (event.payload.paths.length > 0) {
      handler(event.payload.paths)
    }
  })
}

/**
 * 枚举本机操作系统已安装的字体家族名（仅 Tauri 桌面端原生枚举，Web 端返回 `null`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<string[] | null>`：去重排序后的本机字体族名列表
 */
export async function listDesktopSystemFonts(): Promise<string[] | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.desktopListSystemFonts()
  } catch {
    return null
  }
}

/** 替换桌面端内嵌纯 Rust 播放队列并从指定索引起播。 */
export async function playDesktopNativeQueue(opts: {
  tracks: NativeQueueTrackInput[]
  startIndex: number
  initialPositionSeconds?: number | null
  repeatMode?: NativeRepeatMode | null
  volume?: number | null
  muted?: boolean | null
}): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerPlayQueue(
    opts.tracks,
    opts.startIndex,
    opts.initialPositionSeconds ?? null,
    opts.repeatMode ?? null,
    opts.volume ?? null,
    opts.muted ?? null,
  )
}

/** 在不中断当前曲目播放的前提下更新桌面端内嵌播放队列。 */
export async function updateDesktopNativeQueue(
  tracks: NativeQueueTrackInput[],
  currentIndex: number,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerUpdateQueue(tracks, currentIndex)
}

/** 切换桌面端内嵌播放器播放/暂停状态。 */
export async function toggleDesktopNativePlay(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerTogglePlay()
}

/** 恢复或开始桌面端内嵌播放器播放。 */
export async function playDesktopNative(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerPlay()
}

/** 暂停桌面端内嵌播放器播放。 */
export async function pauseDesktopNative(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerPause()
}

/** 停止桌面端内嵌播放器并释放声卡（切离原生引擎时传 `releaseOwner = true`）。 */
export async function stopDesktopNative(
  releaseOwner = false,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerStop(releaseOwner)
}

/** 在桌面端内嵌播放队列切至下一首。 */
export async function nextDesktopNative(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerNext()
}

/** 在桌面端内嵌播放队列切至上一首。 */
export async function previousDesktopNative(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerPrevious()
}

/** 桌面端内嵌播放器跳转到目标秒数。 */
export async function seekDesktopNative(
  positionSeconds: number,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSeek(positionSeconds)
}

/** 设置桌面端内嵌播放器音量（`0..=100`）。 */
export async function setDesktopNativeVolume(
  volume: number,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSetVolume(
    Math.max(0, Math.min(100, Math.round(volume))),
  )
}

/** 设置桌面端内嵌播放器静音状态。 */
export async function setDesktopNativeMute(
  muted: boolean,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSetMute(muted)
}

/** 设置桌面端内嵌播放器循环/随机模式。 */
export async function setDesktopNativeRepeat(
  repeatMode: NativeRepeatMode,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSetRepeat(repeatMode)
}

/** 切换桌面端内嵌播放器目标输出设备（`null` 表示系统默认设备）。 */
export async function setDesktopNativeDevice(
  device: string | null,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSetDevice(device)
}

/** 切换桌面端内嵌播放器独占 / Bit-Perfect 偏好。 */
export async function setDesktopNativeExclusive(
  enabled: boolean,
): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  return await commands.desktopPlayerSetExclusive(enabled)
}

/** 读取桌面端内嵌播放器最新状态快照。 */
export async function getDesktopNativePlayerStatus(): Promise<DesktopPlaybackStateEvent | null> {
  if (!isTauriDesktop()) return null
  try {
    return await commands.desktopPlayerStatus()
  } catch {
    return null
  }
}

/** 枚举本机可用音频输出设备（由桌面端内嵌引擎直接探测，无须依赖本地 sidecar）。 */
export async function listDesktopNativeAudioDevices(): Promise<
  NativeAudioOutputDeviceDto[]
> {
  if (!isTauriDesktop()) return []
  try {
    return await commands.desktopPlayerListDevices()
  } catch {
    return []
  }
}

/** 订阅桌面端内嵌播放器的实时状态推送事件（播放中 ~4Hz，状态变更即时推送）。 */
export async function subscribeDesktopPlaybackState(
  handler: (payload: DesktopPlaybackStateEvent) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  return await events.desktopPlaybackStateEvent.listen((event) => {
    handler(event.payload)
  })
}

/**
 * 订阅桌面端内嵌原生音频引擎的实时 FFT 频谱流（经 Tauri `Channel` 推送）。
 *
 * # 参数
 * - `onFrame`：每帧实时频谱与响度回调
 *
 * # 返回值
 * - `Promise<() => void>`：退订清理函数（调用后立即通知 Rust 层停推并释放抽头）
 */
export async function subscribeDesktopSpectrum(
  onFrame: (frame: DesktopSpectrumFrame) => void,
): Promise<() => void> {
  if (!isTauriDesktop()) return () => {}
  const channel = new Channel<DesktopSpectrumFrame>()
  channel.onmessage = (frame) => {
    onFrame(frame)
  }
  await commands.desktopSubscribeSpectrum(channel)
  return () => {
    channel.onmessage = () => {}
    void commands.desktopSetSpectrumActive(false).catch(() => {})
  }
}

/**
 * 显式通知桌面端原生音频引擎开启/关闭 FFT 频谱推帧（窗口隐藏或切离原生通道时传 `false`）。
 *
 * # 参数
 * - `active`：目标激活状态
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function setDesktopSpectrumActive(active: boolean): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    await commands.desktopSetSpectrumActive(active)
  } catch {
    // 清理阶段忽略 IPC 竞态错误
  }
}

/**
 * 刷新并重新校验本机原生音频设备选择（在本地 ↔ 远端后端切换时自动调用，
 * 确保已配置声卡仍然有效或优雅回退系统默认设备，实现零手动重配）。
 */
export async function refreshDesktopNativeAudioDevice(): Promise<{
  status: DesktopPlaybackStateEvent | null
  devices: NativeAudioOutputDeviceDto[]
}> {
  if (!isTauriDesktop()) {
    return { status: null, devices: [] }
  }
  try {
    const [devices, status] = await Promise.all([
      listDesktopNativeAudioDevices(),
      getDesktopNativePlayerStatus(),
    ])
    const configured = status?.audio_status.configured_device ?? null
    if (
      configured &&
      devices.length > 0 &&
      !devices.some((d) => d.name === configured || d.id === configured)
    ) {
      const resetStatus = await setDesktopNativeDevice(null)
      return { status: resetStatus ?? status, devices }
    }
    return { status, devices }
  } catch {
    return { status: null, devices: [] }
  }
}

/**
 * 将桌面端播控动作映射执行到前端播放器状态机（便于纯逻辑单元测试）。
 *
 * # 参数
 * - `action`：来自托盘/全局媒体键/OS 媒体中心的动作
 * - `controls`：播放器动作接口
 *
 * # 返回值
 * - 无
 */
export function dispatchDesktopMediaAction(
  action: DesktopMediaAction,
  controls: {
    togglePlay: () => void
    setPlaying: (playing: boolean) => void
    stepNext: () => void
    stepPrev: () => void
  },
): void {
  switch (action) {
    case 'play_pause':
      controls.togglePlay()
      break
    case 'play':
      controls.setPlaying(true)
      break
    case 'pause':
    case 'stop':
      controls.setPlaying(false)
      break
    case 'next':
      controls.stepNext()
      break
    case 'previous':
      controls.stepPrev()
      break
  }
}
