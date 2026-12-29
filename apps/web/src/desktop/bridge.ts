import { isTauriDesktop } from '../api/client'
import {
  commands,
  type DaemonSidecarStatus,
  type DesktopFilesDroppedEvent,
  type DesktopMediaAction,
  type DesktopMediaActionEvent,
  type DesktopPrefs_Serialize,
  events,
  type MediaMetadataPayload_Deserialize,
} from './bindings'

export type {
  DaemonSidecarStatus,
  DesktopFilesDroppedEvent,
  DesktopMediaAction,
  DesktopMediaActionEvent,
}
export type DesktopPrefs = DesktopPrefs_Serialize
export type MediaMetadataPayload = MediaMetadataPayload_Deserialize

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
