import { useCallback } from 'react'
import { isTauriDesktop } from '../../api/client'
import {
  type DesktopLyricsSyncEvent,
  type DesktopWindowStateSnapshot,
  setDesktopLyricsLocked,
  setDesktopLyricsOpen,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { findActiveLyricIndex, type RichLyricLine } from '../../lib/lyrics'
import { resolveFloatingLyricPair } from './FloatingLyricsSurface'
import { usePlayerStore } from './playerStore'

export interface LyricsToggleRoutingParams {
  /** 当前是否运行在 Tauri 桌面端容器内。 */
  desktop: boolean
  /** Web 端页内悬浮歌词当前开关状态。 */
  webFloatingOpen: boolean
  /** 桌面端独立透明歌词窗口当前开关状态。 */
  desktopLyricsOpen: boolean
  /** 更新 Web 端页内悬浮歌词开关。 */
  setWebFloatingOpen: (open: boolean) => void
  /** 乐观更新桌面端歌词状态存储。 */
  setDesktopLyricsState: (open: boolean, locked?: boolean) => void
  /** 调用 Rust IPC 打开或关闭独立桌面歌词窗口。 */
  invokeDesktopLyricsOpen: (
    open: boolean,
  ) => Promise<DesktopWindowStateSnapshot | null>
}

/**
 * 统一路由「悬浮歌词 / 桌面歌词」开关动作（纯逻辑函数，便于单测验证桌面端与 Web 端隔离）：
 * - Tauri 桌面端：始终操作独立透明穿透窗口（`desktop-lyrics`），绝不触发页内 `<FloatingLyrics />`；
 * - Web 浏览器：保持原有页内悬浮条 + Document/Video PiP 切换逻辑不变。
 *
 * # 参数
 * - `params`：环境与状态回调依赖
 *
 * # 返回值
 * - `Promise<boolean>`：切换后的目标开关状态
 */
export async function toggleLyricsOverlayForEnv(
  params: LyricsToggleRoutingParams,
): Promise<boolean> {
  if (!params.desktop) {
    const nextWebOpen = !params.webFloatingOpen
    params.setWebFloatingOpen(nextWebOpen)
    return nextWebOpen
  }

  const nextDesktopOpen = !params.desktopLyricsOpen
  params.setDesktopLyricsState(nextDesktopOpen, false)
  try {
    const snap = await params.invokeDesktopLyricsOpen(nextDesktopOpen)
    if (snap) {
      params.setDesktopLyricsState(
        snap.desktop_lyrics_open,
        snap.desktop_lyrics_locked,
      )
      return snap.desktop_lyrics_open
    }
    return nextDesktopOpen
  } catch {
    params.setDesktopLyricsState(params.desktopLyricsOpen)
    return params.desktopLyricsOpen
  }
}

export interface LyricsOverlayControl {
  /** 是否运行在 Tauri 桌面端（独立透明窗口模式）。 */
  isDesktop: boolean
  /** 当前悬浮/桌面歌词是否已开启。 */
  isOpen: boolean
  /** 当前桌面歌词是否处于鼠标穿透锁定态（Web 端恒为 `false`）。 */
  isLocked: boolean
  /** 切换悬浮/桌面歌词开关。 */
  toggleOpen: () => void
  /** 切换桌面歌词鼠标穿透锁定态（仅桌面端且已开启时生效）。 */
  toggleLocked: () => void
  /** 显式设置桌面歌词鼠标穿透锁定态（用于主窗一键解锁）。 */
  setLocked: (locked: boolean) => void
}

/**
 * 供主底栏、沉浸播放页、顶栏与命令面板共用的悬浮/桌面歌词控制 Hook：
 * 自动按运行环境分流到独立桌面窗口或 Web 页内悬浮条。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `LyricsOverlayControl`：状态与操作回调集合
 */
export function useLyricsOverlayControl(): LyricsOverlayControl {
  const desktop = isTauriDesktop()
  const webFloatingOpen = usePlayerStore((s) => s.floatingLyricsOpen)
  const setWebFloatingOpen = usePlayerStore((s) => s.setFloatingLyricsOpen)
  const desktopLyricsOpen = useDesktopOfflineStore((s) => s.desktopLyricsOpen)
  const desktopLyricsLocked = useDesktopOfflineStore(
    (s) => s.desktopLyricsLocked,
  )
  const setDesktopLyricsState = useDesktopOfflineStore(
    (s) => s.setDesktopLyricsState,
  )

  const toggleOpen = useCallback(() => {
    void toggleLyricsOverlayForEnv({
      desktop,
      webFloatingOpen,
      desktopLyricsOpen,
      setWebFloatingOpen,
      setDesktopLyricsState,
      invokeDesktopLyricsOpen: setDesktopLyricsOpen,
    })
  }, [
    desktop,
    desktopLyricsOpen,
    setDesktopLyricsState,
    setWebFloatingOpen,
    webFloatingOpen,
  ])

  const setLocked = useCallback(
    (nextLocked: boolean) => {
      if (!desktop || !desktopLyricsOpen) return
      setDesktopLyricsState(true, nextLocked)
      void setDesktopLyricsLocked(nextLocked)
        .then((snap) => {
          if (snap) {
            setDesktopLyricsState(
              snap.desktop_lyrics_open,
              snap.desktop_lyrics_locked,
            )
          }
        })
        .catch(() => {
          setDesktopLyricsState(desktopLyricsOpen, desktopLyricsLocked)
        })
    },
    [desktop, desktopLyricsLocked, desktopLyricsOpen, setDesktopLyricsState],
  )

  const toggleLocked = useCallback(() => {
    setLocked(!desktopLyricsLocked)
  }, [desktopLyricsLocked, setLocked])

  return {
    isDesktop: desktop,
    isOpen: desktop ? desktopLyricsOpen : webFloatingOpen,
    isLocked: desktop && desktopLyricsOpen ? desktopLyricsLocked : false,
    toggleOpen,
    toggleLocked,
    setLocked,
  }
}

export interface BuildDesktopLyricsPayloadParams {
  /** 已解析的富歌词行数组（含真实逐字或平滑估算切片与双语译文）。 */
  richLines: readonly RichLyricLine[]
  /** 纯文本歌词回退内容。 */
  plainLyrics?: string | null
  /** 当前精确播放位置（秒）。 */
  positionSeconds: number
  /** 当前是否播放中。 */
  isPlaying: boolean
  /** 当前曲目信息。 */
  track?: { title?: string | null; artist?: string | null } | null
  /** 当前歌词字体配置。 */
  font: {
    family: string | null
    id: number | null
    weight: number | null
  }
}

/**
 * 构造发送给独立桌面歌词窗口的完整 `DesktopLyricsSyncEvent` 快照（含逐字时间轴与双语译文）。
 *
 * # 参数
 * - `params`：当前曲目、富歌词行、精确播放秒数与字体偏好
 *
 * # 返回值
 * - `DesktopLyricsSyncEvent`：可直接通过 IPC 广播的富歌词同步快照
 */
export function buildDesktopLyricsSyncPayload(
  params: BuildDesktopLyricsPayloadParams,
): DesktopLyricsSyncEvent {
  const safePosition = Number.isFinite(params.positionSeconds)
    ? Math.max(0, params.positionSeconds)
    : 0
  const title = params.track?.title ?? null
  const artist = params.track?.artist ?? null

  if (params.richLines.length > 0) {
    const activeIdx = Math.max(
      0,
      findActiveLyricIndex(params.richLines, safePosition),
    )
    const currentLine = params.richLines[activeIdx] ?? null
    const nextLine = params.richLines[activeIdx + 1] ?? null
    return {
      title,
      artist,
      primary_line: currentLine?.text || title || '纯音乐，请欣赏',
      secondary_line: nextLine?.text ?? null,
      synced: true,
      is_playing: params.isPlaying,
      lyrics_font_family: params.font.family,
      lyrics_font_id: params.font.id,
      lyrics_font_weight: params.font.weight,
      position_seconds: safePosition,
      line_start_seconds: currentLine ? currentLine.startTime : null,
      line_end_seconds: currentLine ? currentLine.endTime : null,
      translated_line: currentLine?.translatedText?.trim() || null,
      words: currentLine
        ? currentLine.words.map((w) => ({
            start_seconds: w.startTime,
            end_seconds: w.endTime,
            text: w.word,
          }))
        : [],
    }
  }

  const fallback = resolveFloatingLyricPair(
    [],
    params.plainLyrics,
    safePosition,
    title,
    artist,
  )
  return {
    title,
    artist,
    primary_line: fallback.primary,
    secondary_line: fallback.secondary,
    synced: false,
    is_playing: params.isPlaying,
    lyrics_font_family: params.font.family,
    lyrics_font_id: params.font.id,
    lyrics_font_weight: params.font.weight,
    position_seconds: safePosition,
    line_start_seconds: null,
    line_end_seconds: null,
    translated_line: null,
    words: [],
  }
}

/**
 * 将独立桌面歌词窗收到的 `DesktopLyricsSyncEvent` 还原为 `<AnimatedLyricLine />` 所需的 `RichLyricLine`。
 *
 * # 参数
 * - `payload`：来自主窗口的实时歌词同步快照
 *
 * # 返回值
 * - `RichLyricLine | null`：存在同步逐字切片时返回富歌词行，否则返回 `null`
 */
export function buildRichLineFromDesktopPayload(
  payload: DesktopLyricsSyncEvent,
): RichLyricLine | null {
  if (!payload.synced || !payload.words || payload.words.length === 0) {
    return null
  }
  const words = payload.words.map((w) => {
    const startTime = Math.max(0, w.start_seconds ?? 0)
    const rawEnd = w.end_seconds ?? startTime + 0.05
    return {
      word: w.text,
      startTime,
      endTime: Math.max(startTime + 0.02, rawEnd),
    }
  })
  const firstStart = words[0]?.startTime ?? 0
  const lastEnd = words[words.length - 1]?.endTime ?? firstStart + 4
  const startTime = Math.max(0, payload.line_start_seconds ?? firstStart)
  const endTime = Math.max(
    startTime + 0.05,
    payload.line_end_seconds ?? lastEnd,
  )

  return {
    timestampSeconds: startTime,
    startTime,
    endTime,
    text: payload.primary_line,
    words,
    isWordSynced: true,
    translatedText: payload.translated_line ?? undefined,
  }
}

export interface InterpolateLyricTimeParams {
  /** 最近一次收到主窗口快照时的播放锚点秒数。 */
  anchorPositionSeconds: number
  /** 收到锚点快照时的单调时钟毫秒数（`performance.now()`）。 */
  anchorTimestampMs: number
  /** 当前帧单调时钟毫秒数（`performance.now()`）。 */
  nowTimestampMs: number
  /** 当前是否处于播放态。 */
  isPlaying: boolean
  /** 当前行结束秒数（用于防止主窗口断连后本地时钟无限漂移）。 */
  lineEndSeconds?: number | null
}

/**
 * 独立桌面歌词窗本地 60fps 时钟插值计算（纯函数）：
 * - 暂停态直接返回锚点秒数，避免指针抖动；
 * - 播放态按 `performance.now()` 差值平滑推进，并在超过当前行尾 + 1.5s 时温和封顶。
 *
 * # 参数
 * - `params`：锚点时间、当前帧时钟、播停状态与行尾上限
 *
 * # 返回值
 * - `number`：当前帧应渲染的实时播放秒数
 */
export function computeInterpolatedLyricTime(
  params: InterpolateLyricTimeParams,
): number {
  const base = Number.isFinite(params.anchorPositionSeconds)
    ? Math.max(0, params.anchorPositionSeconds)
    : 0
  if (!params.isPlaying) {
    return base
  }
  const elapsedSeconds = Math.max(
    0,
    (params.nowTimestampMs - params.anchorTimestampMs) / 1000,
  )
  const projected = base + elapsedSeconds
  if (params.lineEndSeconds != null && Number.isFinite(params.lineEndSeconds)) {
    const ceiling = Math.max(base, params.lineEndSeconds + 1.5)
    return Math.min(projected, ceiling)
  }
  return projected
}
