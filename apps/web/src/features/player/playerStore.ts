import { create } from 'zustand'
import {
  type AudioEngineStatus,
  isTauriDesktop,
  type StreamQuality,
} from '../../api/client'

export type OutputTarget = 'desktop-native' | 'browser' | 'remote-daemon'
export type RepeatMode = 'list' | 'one' | 'shuffle'

/** 播放来源上下文（用于精确统计歌单、文件夹、专辑与全库收听归属）。 */
export interface PlayContextMeta {
  kind: string
  key: string
}

function inferPlayContext(label: string): PlayContextMeta {
  const trimmed = label.trim()
  if (trimmed === '我喜欢的音乐') {
    return { kind: 'favorites', key: 'favorites' }
  }
  if (trimmed.startsWith('专辑 · ')) {
    return { kind: 'album', key: `album:${trimmed.slice(5)}` }
  }
  if (trimmed.startsWith('歌单 · ')) {
    return { kind: 'playlist', key: `playlist:${trimmed.slice(5)}` }
  }
  if (trimmed.startsWith('文件夹 · ')) {
    return { kind: 'folder', key: `folder:${trimmed.slice(6)}` }
  }
  return { kind: 'library', key: 'library' }
}

export interface PlayableTrack {
  id: number
  title: string
  artist: string
  album?: string | null
  durationSeconds?: number | null
  lyricsSourceKind?: string
  /** 是否红心喜欢（纯 SQLite 持久化）。 */
  isFavorite?: boolean
  /** 半星评分（`0..=10`，`0` 表示未评分，`1..=10` 对应 `0.5..=5.0` 星）。 */
  rating?: number
  /** 源音频文件修改时间戳（秒，用于音频流 URL 版本指纹以启用浏览器原生 HTTP 缓存）。 */
  fileMtime?: number | null
  /** 可选稳定音频内容哈希（用于远端三件套离线缓存键）。 */
  audioHash?: string | null
  /** 可选源音频容器扩展名提示（如 `flac` / `mp3`）。 */
  sourceFormat?: string | null
}

/** 刮削实景预览前保存的播放现场快照，用于在退出预览时无损恢复原播放列表、进度与循环模式。 */
export interface ScrapePreviewPlaybackSnapshot {
  wasSameTrack: boolean
  tracks: PlayableTrack[]
  currentIndex: number
  playlistLabel: string
  playlistContext: PlayContextMeta
  positionSeconds: number
  durationSeconds: number
  isPlaying: boolean
  repeatMode: RepeatMode
  immersiveOpen: boolean
}

interface PlayerStoreState {
  /** 出声通道：Tauri 桌面端默认 `desktop-native` 内嵌纯 Rust 引擎，Web 浏览器默认 `browser`，也支持遥控 `remote-daemon`。 */
  outputTarget: OutputTarget
  /** 桌面端内嵌原生音频引擎实时状态快照（由 `DesktopPlaybackStateEvent` 实时推送）。 */
  nativeAudioStatus: AudioEngineStatus | null
  /** 桌面端内嵌原生引擎当前是否命中本地离线缓存池播放。 */
  nativePlayingFromCache: boolean
  /** 远程流媒体音质档位：Web 默认 `balanced`（192k 省流快起播），桌面端默认 `original`（原文件无损）。 */
  streamQuality: StreamQuality
  /** 当前播放列表来源名称（如「全部歌曲」或「歌单 · 夏日精选」）。 */
  playlistLabel: string
  /** 当前播放列表结构化来源上下文（供听歌统计精确归属到歌单/专辑/文件夹）。 */
  playlistContext: PlayContextMeta
  /** 当前播放列表曲目集合（随点击曲库/歌单/专辑自动生成，摒弃抽象队列）。 */
  tracks: PlayableTrack[]
  /** 当前播放曲目在 `tracks` 中的索引。 */
  currentIndex: number
  /** 是否处于播放中。 */
  isPlaying: boolean
  /** 当前播放秒数。 */
  positionSeconds: number
  /** 当前曲目总时长秒数。 */
  durationSeconds: number
  /** 音量（0..=100）。 */
  volume: number
  /** 是否静音。 */
  muted: boolean
  /** 播放循环/随机模式。 */
  repeatMode: RepeatMode
  /** 待同步到音频引擎的显式 Seek 目标秒数（序号自增触发）。 */
  seekRequest: { seq: number; seconds: number } | null
  /** 是否打开居中沉浸播放/歌词页。 */
  immersiveOpen: boolean
  /** 是否打开右侧「当前播放列表」抽屉。 */
  playlistDrawerOpen: boolean
  /** 是否开启独立悬浮歌词条 / 独立置顶歌词窗。 */
  floatingLyricsOpen: boolean
  /** 当前是否处于刮削实景预览态（预览期间禁止覆盖持久化播放列表）。 */
  scrapePreviewActive: boolean
  /** 预览非当前播放曲目时静默跳过听歌统计上报，防止污染用户收听足迹。 */
  scrapePreviewSuppressStats: boolean

  setOutputTarget: (target: OutputTarget) => void
  setNativeAudioStatus: (status: AudioEngineStatus | null) => void
  syncFromNativePlayback: (patch: {
    currentIndex?: number
    isPlaying?: boolean
    positionSeconds?: number
    durationSeconds?: number
    audioStatus?: AudioEngineStatus | null
    playingFromCache?: boolean
  }) => void
  setStreamQuality: (quality: StreamQuality) => void
  playFromList: (
    tracks: PlayableTrack[],
    startIndex: number,
    label: string,
    context?: PlayContextMeta,
    initialPositionSeconds?: number,
  ) => void
  insertPlayNext: (track: PlayableTrack) => void
  selectIndex: (index: number) => void
  removeAt: (index: number) => void
  clearPlaylist: () => void
  togglePlay: () => void
  setPlaying: (playing: boolean) => void
  stepNext: (autoAdvance?: boolean) => void
  stepPrev: () => void
  seekTo: (seconds: number) => void
  syncClock: (positionSeconds: number, durationSeconds?: number) => void
  setVolume: (volume: number) => void
  toggleMute: () => void
  cycleRepeatMode: () => void
  setImmersiveOpen: (open: boolean) => void
  setPlaylistDrawerOpen: (open: boolean) => void
  setFloatingLyricsOpen: (open: boolean) => void
  patchTrackPreference: (
    songId: number,
    patch: { isFavorite?: boolean; rating?: number },
  ) => void
  patchTrackMetadata: (
    songId: number,
    patch: { title?: string; artist?: string; album?: string | null },
  ) => void
  /** 进入刮削实景预览：自动开启临时单曲循环并隔离持久化；非当前曲时自动试播目标曲并返回原快照。 */
  enterScrapePreviewPlayback: (
    previewTrack: PlayableTrack,
  ) => ScrapePreviewPlaybackSnapshot
  /** 退出刮削实景预览：按快照无损恢复原播放列表、循环模式与断点进度。 */
  exitScrapePreviewPlayback: (snapshot: ScrapePreviewPlaybackSnapshot) => void
}

const OUTPUT_STORAGE_KEY = 'melo.v2.outputTarget'
const QUALITY_STORAGE_KEY = 'melo.v2.streamQuality'
const FLOATING_LYRICS_STORAGE_KEY = 'melo.v2.floatingLyricsOpen'
const PLAYER_SESSION_STORAGE_KEY = 'melo.v2.playerSession'
/** 轻量化播放标量状态（约 120 字节）：进度/音量/循环/切歌仅写此 key，避免每 1.5s 重序列化数百 KB 曲目列表。 */
const PLAYER_STATE_STORAGE_KEY = 'melo.v2.playerState'
const CLOCK_PERSIST_INTERVAL_MS = 1500
const FALLBACK_WINDOW_RADIUS = 200

interface PersistedPlayerLightweightState {
  trackId: number | null
  currentIndex: number
  positionSeconds: number
  durationSeconds: number
  volume: number
  muted: boolean
  repeatMode: RepeatMode
  immersiveOpen: boolean
}

/** 持久化到 localStorage 的播放现场快照（刷新后不丢当前歌单、曲目、进度、音量、循环模式与沉浸播放页开关）。 */
export interface PersistedPlayerSession {
  playlistLabel: string
  playlistContext?: PlayContextMeta
  tracks: PlayableTrack[]
  currentIndex: number
  positionSeconds: number
  durationSeconds: number
  volume: number
  muted: boolean
  repeatMode: RepeatMode
  immersiveOpen: boolean
}

const DEFAULT_SESSION: PersistedPlayerSession = {
  playlistLabel: '全部歌曲',
  playlistContext: { kind: 'library', key: 'library' },
  tracks: [],
  currentIndex: -1,
  positionSeconds: 0,
  durationSeconds: 0,
  volume: 82,
  muted: false,
  repeatMode: 'list',
  immersiveOpen: false,
}

function sanitizeTrack(raw: unknown): PlayableTrack | null {
  if (!raw || typeof raw !== 'object') return null
  const item = raw as Partial<PlayableTrack>
  if (typeof item.id !== 'number' || !Number.isFinite(item.id)) return null
  if (typeof item.title !== 'string') return null
  return {
    id: item.id,
    title: item.title,
    artist: typeof item.artist === 'string' ? item.artist : '',
    album: typeof item.album === 'string' ? item.album : null,
    durationSeconds:
      typeof item.durationSeconds === 'number' &&
      Number.isFinite(item.durationSeconds)
        ? item.durationSeconds
        : null,
    lyricsSourceKind:
      typeof item.lyricsSourceKind === 'string'
        ? item.lyricsSourceKind
        : undefined,
    isFavorite:
      typeof item.isFavorite === 'boolean' ? item.isFavorite : undefined,
    rating:
      typeof item.rating === 'number' && Number.isFinite(item.rating)
        ? item.rating
        : undefined,
    fileMtime:
      typeof item.fileMtime === 'number' &&
      Number.isFinite(item.fileMtime) &&
      item.fileMtime > 0
        ? Math.trunc(item.fileMtime)
        : null,
    audioHash:
      typeof item.audioHash === 'string' && item.audioHash.trim()
        ? item.audioHash.trim()
        : null,
    sourceFormat:
      typeof item.sourceFormat === 'string' && item.sourceFormat.trim()
        ? item.sourceFormat.trim()
        : null,
  }
}

/**
 * 从 localStorage 恢复上次播放现场快照（刷新后保持暂停态，等待用户点击播放从断点续播）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `PersistedPlayerSession`：校验并夹紧后的合法播放现场
 */
export function loadPersistedPlayerSession(): PersistedPlayerSession {
  if (typeof window === 'undefined') return DEFAULT_SESSION
  try {
    const raw = window.localStorage.getItem(PLAYER_SESSION_STORAGE_KEY)
    if (!raw) return DEFAULT_SESSION
    const parsed = JSON.parse(raw) as Partial<PersistedPlayerSession>
    const tracks = Array.isArray(parsed.tracks)
      ? parsed.tracks
          .map(sanitizeTrack)
          .filter((item): item is PlayableTrack => item !== null)
      : []
    const currentIndex =
      typeof parsed.currentIndex === 'number' &&
      Number.isInteger(parsed.currentIndex) &&
      parsed.currentIndex >= 0 &&
      parsed.currentIndex < tracks.length
        ? parsed.currentIndex
        : tracks.length > 0
          ? 0
          : -1
    const activeTrack = currentIndex >= 0 ? tracks[currentIndex] : null
    const rawDuration =
      typeof parsed.durationSeconds === 'number' &&
      Number.isFinite(parsed.durationSeconds) &&
      parsed.durationSeconds > 0
        ? parsed.durationSeconds
        : (activeTrack?.durationSeconds ?? 0)
    const rawPosition =
      typeof parsed.positionSeconds === 'number' &&
      Number.isFinite(parsed.positionSeconds) &&
      parsed.positionSeconds >= 0
        ? parsed.positionSeconds
        : 0
    const positionSeconds =
      rawDuration > 0 ? Math.min(rawPosition, rawDuration) : rawPosition
    const volume =
      typeof parsed.volume === 'number' && Number.isFinite(parsed.volume)
        ? Math.max(0, Math.min(100, Math.round(parsed.volume)))
        : DEFAULT_SESSION.volume
    const repeatMode: RepeatMode =
      parsed.repeatMode === 'list' ||
      parsed.repeatMode === 'one' ||
      parsed.repeatMode === 'shuffle'
        ? parsed.repeatMode
        : DEFAULT_SESSION.repeatMode
    const resolvedLabel =
      typeof parsed.playlistLabel === 'string' && parsed.playlistLabel.trim()
        ? parsed.playlistLabel
        : DEFAULT_SESSION.playlistLabel
    const resolvedContext =
      parsed.playlistContext &&
      typeof parsed.playlistContext.kind === 'string' &&
      typeof parsed.playlistContext.key === 'string'
        ? parsed.playlistContext
        : inferPlayContext(resolvedLabel)
    const baseSession: PersistedPlayerSession = {
      playlistLabel: resolvedLabel,
      playlistContext: resolvedContext,
      tracks,
      currentIndex,
      positionSeconds: currentIndex >= 0 ? positionSeconds : 0,
      durationSeconds: currentIndex >= 0 ? rawDuration : 0,
      volume,
      muted: typeof parsed.muted === 'boolean' ? parsed.muted : false,
      repeatMode,
      immersiveOpen:
        currentIndex >= 0 && typeof parsed.immersiveOpen === 'boolean'
          ? parsed.immersiveOpen
          : false,
    }

    const rawLight = window.localStorage.getItem(PLAYER_STATE_STORAGE_KEY)
    if (!rawLight) return baseSession
    try {
      const light = JSON.parse(
        rawLight,
      ) as Partial<PersistedPlayerLightweightState>
      let overlaidIndex = baseSession.currentIndex
      if (
        typeof light.currentIndex === 'number' &&
        Number.isInteger(light.currentIndex) &&
        light.currentIndex >= 0 &&
        light.currentIndex < tracks.length &&
        (light.trackId == null ||
          tracks[light.currentIndex]?.id === light.trackId)
      ) {
        overlaidIndex = light.currentIndex
      } else if (
        typeof light.trackId === 'number' &&
        Number.isFinite(light.trackId)
      ) {
        const matched = tracks.findIndex((t) => t.id === light.trackId)
        if (matched >= 0) overlaidIndex = matched
      }

      const overlaidTrack = overlaidIndex >= 0 ? tracks[overlaidIndex] : null
      const overlaidDuration =
        typeof light.durationSeconds === 'number' &&
        Number.isFinite(light.durationSeconds) &&
        light.durationSeconds > 0
          ? light.durationSeconds
          : (overlaidTrack?.durationSeconds ?? baseSession.durationSeconds)
      const overlaidRawPos =
        typeof light.positionSeconds === 'number' &&
        Number.isFinite(light.positionSeconds) &&
        light.positionSeconds >= 0
          ? light.positionSeconds
          : baseSession.positionSeconds
      const overlaidPos =
        overlaidDuration > 0
          ? Math.min(overlaidRawPos, overlaidDuration)
          : overlaidRawPos
      const overlaidVolume =
        typeof light.volume === 'number' && Number.isFinite(light.volume)
          ? Math.max(0, Math.min(100, Math.round(light.volume)))
          : baseSession.volume
      const overlaidRepeat: RepeatMode =
        light.repeatMode === 'list' ||
        light.repeatMode === 'one' ||
        light.repeatMode === 'shuffle'
          ? light.repeatMode
          : baseSession.repeatMode

      return {
        ...baseSession,
        currentIndex: overlaidIndex,
        positionSeconds: overlaidIndex >= 0 ? overlaidPos : 0,
        durationSeconds: overlaidIndex >= 0 ? overlaidDuration : 0,
        volume: overlaidVolume,
        muted:
          typeof light.muted === 'boolean' ? light.muted : baseSession.muted,
        repeatMode: overlaidRepeat,
        immersiveOpen:
          overlaidIndex >= 0 && typeof light.immersiveOpen === 'boolean'
            ? light.immersiveOpen
            : baseSession.immersiveOpen,
      }
    } catch {
      return baseSession
    }
  } catch {
    return DEFAULT_SESSION
  }
}

/**
 * 仅持久化轻量化播放标量状态（约 120 字节），供高频进度同步、音量/循环切换与切歌使用，
 * 避免重复序列化数千首曲目列表阻塞主线程。
 *
 * # 参数
 * - `session`：当前播放现场快照
 *
 * # 返回值
 * - `void`
 */
export function savePersistedPlayerLightweightState(
  session: PersistedPlayerSession,
): void {
  if (typeof window === 'undefined') return
  const activeTrack =
    session.currentIndex >= 0 && session.currentIndex < session.tracks.length
      ? session.tracks[session.currentIndex]
      : null
  const payload: PersistedPlayerLightweightState = {
    trackId: activeTrack?.id ?? null,
    currentIndex: session.currentIndex,
    positionSeconds: Math.max(0, Math.round(session.positionSeconds * 10) / 10),
    durationSeconds: Math.max(0, session.durationSeconds),
    volume: session.volume,
    muted: session.muted,
    repeatMode: session.repeatMode,
    immersiveOpen: session.currentIndex >= 0 ? session.immersiveOpen : false,
  }
  try {
    window.localStorage.setItem(
      PLAYER_STATE_STORAGE_KEY,
      JSON.stringify(payload),
    )
  } catch {
    // 忽略无痕/受限存储环境
  }
}

/**
 * 将当前播放现场写入 localStorage；若超大曲库列表触及浏览器配额，自动裁剪为当前曲目周围窗口兜底保存。
 *
 * # 参数
 * - `session`：待保存的播放现场快照
 *
 * # 返回值
 * - `void`
 */
export function savePersistedPlayerSession(
  session: PersistedPlayerSession,
): void {
  if (typeof window === 'undefined') return
  const payload: PersistedPlayerSession = {
    playlistLabel: session.playlistLabel,
    playlistContext:
      session.playlistContext ?? inferPlayContext(session.playlistLabel),
    tracks: session.tracks,
    currentIndex: session.currentIndex,
    positionSeconds: Math.max(0, Math.round(session.positionSeconds * 10) / 10),
    durationSeconds: Math.max(0, session.durationSeconds),
    volume: session.volume,
    muted: session.muted,
    repeatMode: session.repeatMode,
    immersiveOpen: session.currentIndex >= 0 ? session.immersiveOpen : false,
  }
  try {
    window.localStorage.setItem(
      PLAYER_SESSION_STORAGE_KEY,
      JSON.stringify(payload),
    )
    window.localStorage.removeItem(PLAYER_STATE_STORAGE_KEY)
  } catch {
    // 歌单极大触发配额限制时，保留当前曲目周围窗口，确保当前歌与断点进度绝不丢失
    if (payload.tracks.length === 0 || payload.currentIndex < 0) return
    const start = Math.max(0, payload.currentIndex - FALLBACK_WINDOW_RADIUS)
    const end = Math.min(
      payload.tracks.length,
      payload.currentIndex + FALLBACK_WINDOW_RADIUS + 1,
    )
    const trimmed: PersistedPlayerSession = {
      ...payload,
      tracks: payload.tracks.slice(start, end),
      currentIndex: payload.currentIndex - start,
    }
    try {
      window.localStorage.setItem(
        PLAYER_SESSION_STORAGE_KEY,
        JSON.stringify(trimmed),
      )
      window.localStorage.removeItem(PLAYER_STATE_STORAGE_KEY)
    } catch {
      // 忽略无痕/受限存储环境
    }
  }
}

function resolveInitialFloatingLyricsOpen(): boolean {
  if (typeof window === 'undefined' || isTauriDesktop()) return false
  return window.localStorage.getItem(FLOATING_LYRICS_STORAGE_KEY) === '1'
}

/**
 * 读取默认出声目标并迁移旧 `'daemon'` 持久化值：
 * - Tauri 桌面端默认 `'desktop-native'`，旧 `'daemon'` 自动迁移为 `'desktop-native'`；
 * - Web 浏览器默认 `'browser'`，旧 `'daemon'` 自动迁移为 `'remote-daemon'`（且不允许停留于 `'desktop-native'`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `OutputTarget`：规范化后的初始出声模式
 */
export function resolveInitialOutputTarget(): OutputTarget {
  const desktop = isTauriDesktop()
  if (typeof window !== 'undefined') {
    const saved = window.localStorage.getItem(OUTPUT_STORAGE_KEY)
    if (saved === 'desktop-native') {
      return desktop ? 'desktop-native' : 'browser'
    }
    if (saved === 'browser' || saved === 'remote-daemon') {
      return saved
    }
    if (saved === 'daemon') {
      const migrated: OutputTarget = desktop
        ? 'desktop-native'
        : 'remote-daemon'
      try {
        window.localStorage.setItem(OUTPUT_STORAGE_KEY, migrated)
      } catch {
        // 忽略无痕/受限存储环境
      }
      return migrated
    }
  }
  return desktop ? 'desktop-native' : 'browser'
}

/**
 * 读取默认流媒体音质档位：Web 默认 `balanced`（192k 省流快起播），桌面端默认 `original`（无损直出）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `StreamQuality`：初始音质档位
 */
export function resolveInitialStreamQuality(): StreamQuality {
  if (typeof window !== 'undefined') {
    const saved = window.localStorage.getItem(QUALITY_STORAGE_KEY)
    if (
      saved === 'original' ||
      saved === 'high' ||
      saved === 'balanced' ||
      saved === 'saver'
    ) {
      return saved
    }
  }
  return isTauriDesktop() ? 'original' : 'balanced'
}

const initialSession = loadPersistedPlayerSession()
let lastClockPersistedAt = 0
let lastClockPersistedPosition = initialSession.positionSeconds

function snapshotFromState(state: PlayerStoreState): PersistedPlayerSession {
  return {
    playlistLabel: state.playlistLabel,
    playlistContext: state.playlistContext,
    tracks: state.tracks,
    currentIndex: state.currentIndex,
    positionSeconds: state.positionSeconds,
    durationSeconds: state.durationSeconds,
    volume: state.volume,
    muted: state.muted,
    repeatMode: state.repeatMode,
    immersiveOpen: state.immersiveOpen,
  }
}

export const usePlayerStore = create<PlayerStoreState>((set, get) => {
  /** 曲目列表发生结构性变化时全量写盘（同时清理轻量化覆盖键）。 */
  const persistFullSessionNow = () => {
    const state = get()
    if (state.scrapePreviewActive) return
    const snap = snapshotFromState(state)
    lastClockPersistedAt = Date.now()
    lastClockPersistedPosition = snap.positionSeconds
    savePersistedPlayerSession(snap)
  }

  /** 仅标量播放状态变化时写入 ~120B 轻量化键，避免重序列化整个播放列表。 */
  const persistStateNow = () => {
    const state = get()
    if (state.scrapePreviewActive) return
    const snap = snapshotFromState(state)
    lastClockPersistedAt = Date.now()
    lastClockPersistedPosition = snap.positionSeconds
    savePersistedPlayerLightweightState(snap)
  }

  return {
    outputTarget: resolveInitialOutputTarget(),
    nativeAudioStatus: null,
    nativePlayingFromCache: false,
    streamQuality: resolveInitialStreamQuality(),
    playlistLabel: initialSession.playlistLabel,
    playlistContext:
      initialSession.playlistContext ??
      inferPlayContext(initialSession.playlistLabel),
    tracks: initialSession.tracks,
    currentIndex: initialSession.currentIndex,
    isPlaying: false,
    positionSeconds: initialSession.positionSeconds,
    durationSeconds: initialSession.durationSeconds,
    volume: initialSession.volume,
    muted: initialSession.muted,
    repeatMode: initialSession.repeatMode,
    seekRequest: null,
    immersiveOpen: initialSession.immersiveOpen,
    playlistDrawerOpen: false,
    floatingLyricsOpen: resolveInitialFloatingLyricsOpen(),
    scrapePreviewActive: false,
    scrapePreviewSuppressStats: false,

    setOutputTarget: (outputTarget) => {
      const normalized: OutputTarget =
        outputTarget === 'desktop-native' && !isTauriDesktop()
          ? 'browser'
          : outputTarget
      set({
        outputTarget: normalized,
        isPlaying: false,
        nativePlayingFromCache: false,
      })
      if (typeof window !== 'undefined') {
        try {
          window.localStorage.setItem(OUTPUT_STORAGE_KEY, normalized)
        } catch {
          // 忽略无痕/受限存储环境
        }
      }
    },

    setNativeAudioStatus: (nativeAudioStatus) => set({ nativeAudioStatus }),

    syncFromNativePlayback: (patch) => {
      let structuralChanged = false
      set((prev) => {
        const nextIndex =
          patch.currentIndex !== undefined &&
          patch.currentIndex >= 0 &&
          patch.currentIndex < prev.tracks.length
            ? patch.currentIndex
            : prev.currentIndex
        if (nextIndex !== prev.currentIndex) {
          structuralChanged = true
        }
        const nextPlaying =
          patch.isPlaying !== undefined ? patch.isPlaying : prev.isPlaying
        if (nextPlaying !== prev.isPlaying) {
          structuralChanged = true
        }
        const nextPosition =
          patch.positionSeconds !== undefined &&
          Number.isFinite(patch.positionSeconds)
            ? Math.max(0, patch.positionSeconds)
            : prev.positionSeconds
        const nextDuration =
          patch.durationSeconds !== undefined &&
          Number.isFinite(patch.durationSeconds) &&
          patch.durationSeconds > 0
            ? patch.durationSeconds
            : nextIndex !== prev.currentIndex
              ? (prev.tracks[nextIndex]?.durationSeconds ??
                prev.durationSeconds)
              : prev.durationSeconds
        return {
          currentIndex: nextIndex,
          isPlaying: nextPlaying,
          positionSeconds: nextPosition,
          durationSeconds: nextDuration,
          ...(patch.audioStatus !== undefined
            ? { nativeAudioStatus: patch.audioStatus }
            : {}),
          ...(patch.playingFromCache !== undefined
            ? { nativePlayingFromCache: patch.playingFromCache }
            : {}),
        }
      })
      const now = Date.now()
      const currentPos = get().positionSeconds
      if (
        structuralChanged ||
        now - lastClockPersistedAt >= CLOCK_PERSIST_INTERVAL_MS ||
        Math.abs(currentPos - lastClockPersistedPosition) >= 2
      ) {
        persistStateNow()
      }
    },

    setStreamQuality: (streamQuality) => {
      set({ streamQuality })
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(QUALITY_STORAGE_KEY, streamQuality)
      }
    },

    playFromList: (
      tracks,
      startIndex,
      label,
      context,
      initialPositionSeconds,
    ) => {
      if (tracks.length === 0) return
      const clamped = Math.max(0, Math.min(startIndex, tracks.length - 1))
      const target = tracks[clamped]
      const startOffset =
        initialPositionSeconds !== undefined &&
        Number.isFinite(initialPositionSeconds) &&
        initialPositionSeconds > 0
          ? initialPositionSeconds
          : 0
      const nextSeekSeq =
        startOffset > 0 ? (get().seekRequest?.seq ?? 0) + 1 : null
      set({
        tracks: [...tracks],
        currentIndex: clamped,
        playlistLabel: label,
        playlistContext: context ?? inferPlayContext(label),
        isPlaying: true,
        positionSeconds: startOffset,
        durationSeconds: target?.durationSeconds ?? 0,
        ...(nextSeekSeq !== null
          ? { seekRequest: { seq: nextSeekSeq, seconds: startOffset } }
          : {}),
      })
      persistFullSessionNow()
    },

    insertPlayNext: (track) => {
      const { tracks, currentIndex } = get()
      if (tracks.length === 0 || currentIndex < 0) {
        set({
          tracks: [track],
          currentIndex: 0,
          playlistLabel: '临时播放列表',
          isPlaying: true,
          positionSeconds: 0,
          durationSeconds: track.durationSeconds ?? 0,
        })
        persistFullSessionNow()
        return
      }
      const nextTracks = [...tracks]
      const insertAt = Math.min(currentIndex + 1, nextTracks.length)
      nextTracks.splice(insertAt, 0, track)
      set({ tracks: nextTracks })
      persistFullSessionNow()
    },

    selectIndex: (index) => {
      const { tracks } = get()
      if (index < 0 || index >= tracks.length) return
      const target = tracks[index]
      set({
        currentIndex: index,
        isPlaying: true,
        positionSeconds: 0,
        durationSeconds: target?.durationSeconds ?? 0,
      })
      persistStateNow()
    },

    removeAt: (index) => {
      const { tracks, currentIndex } = get()
      if (index < 0 || index >= tracks.length) return
      const nextTracks = tracks.filter((_, idx) => idx !== index)
      if (nextTracks.length === 0) {
        set({
          tracks: [],
          currentIndex: -1,
          isPlaying: false,
          positionSeconds: 0,
          durationSeconds: 0,
        })
        persistFullSessionNow()
        return
      }
      let nextIndex = currentIndex
      if (index < currentIndex) {
        nextIndex = currentIndex - 1
      } else if (index === currentIndex) {
        nextIndex = Math.min(index, nextTracks.length - 1)
      }
      set({ tracks: nextTracks, currentIndex: nextIndex })
      persistFullSessionNow()
    },

    clearPlaylist: () => {
      set({
        tracks: [],
        currentIndex: -1,
        isPlaying: false,
        positionSeconds: 0,
        durationSeconds: 0,
      })
      persistFullSessionNow()
    },

    togglePlay: () => {
      const { tracks, currentIndex, isPlaying } = get()
      if (tracks.length === 0) return
      if (currentIndex < 0) {
        set({ currentIndex: 0, isPlaying: true })
        persistStateNow()
        return
      }
      set({ isPlaying: !isPlaying })
      // 暂停瞬间立即保存精确播放秒数，刷新不丢进度
      if (isPlaying) persistStateNow()
    },

    setPlaying: (isPlaying) => {
      set({ isPlaying })
      if (!isPlaying) persistStateNow()
    },

    stepNext: (autoAdvance = false) => {
      const { tracks, currentIndex, repeatMode, seekRequest } = get()
      if (tracks.length === 0) return
      if (autoAdvance && repeatMode === 'one') {
        const nextSeq = (seekRequest?.seq ?? 0) + 1
        set({
          positionSeconds: 0,
          isPlaying: true,
          seekRequest: { seq: nextSeq, seconds: 0 },
        })
        persistStateNow()
        return
      }
      let nextIndex: number
      if (repeatMode === 'shuffle' && tracks.length > 1) {
        nextIndex = Math.floor(Math.random() * tracks.length)
        if (nextIndex === currentIndex) {
          nextIndex = (currentIndex + 1) % tracks.length
        }
      } else {
        nextIndex = (currentIndex + 1) % tracks.length
      }
      const target = tracks[nextIndex]
      set({
        currentIndex: nextIndex,
        isPlaying: true,
        positionSeconds: 0,
        durationSeconds: target?.durationSeconds ?? 0,
      })
      persistStateNow()
    },

    stepPrev: () => {
      const { tracks, currentIndex, positionSeconds, seekRequest } = get()
      if (tracks.length === 0) return
      // 已播放超过 4 秒时，点「上一首」优先回到本曲开头，符合主流播放器习惯
      if (positionSeconds > 4) {
        const nextSeq = (seekRequest?.seq ?? 0) + 1
        set({
          positionSeconds: 0,
          seekRequest: { seq: nextSeq, seconds: 0 },
        })
        persistStateNow()
        return
      }
      const prevIndex = (currentIndex - 1 + tracks.length) % tracks.length
      const target = tracks[prevIndex]
      set({
        currentIndex: prevIndex,
        isPlaying: true,
        positionSeconds: 0,
        durationSeconds: target?.durationSeconds ?? 0,
      })
      persistStateNow()
    },

    seekTo: (seconds) => {
      const clamped = Math.max(0, seconds)
      const nextSeq = (get().seekRequest?.seq ?? 0) + 1
      set({
        positionSeconds: clamped,
        seekRequest: { seq: nextSeq, seconds: clamped },
      })
      persistStateNow()
    },

    syncClock: (positionSeconds, durationSeconds) => {
      set((prev) => ({
        positionSeconds,
        durationSeconds:
          durationSeconds != null &&
          Number.isFinite(durationSeconds) &&
          durationSeconds > 0
            ? durationSeconds
            : prev.durationSeconds,
      }))
      const now = Date.now()
      if (
        now - lastClockPersistedAt >= CLOCK_PERSIST_INTERVAL_MS ||
        Math.abs(positionSeconds - lastClockPersistedPosition) >= 2
      ) {
        persistStateNow()
      }
    },

    setVolume: (volume) => {
      set({
        volume: Math.max(0, Math.min(100, Math.round(volume))),
        muted: false,
      })
      persistStateNow()
    },

    toggleMute: () => {
      set((prev) => ({ muted: !prev.muted }))
      persistStateNow()
    },

    cycleRepeatMode: () => {
      const order: RepeatMode[] = ['list', 'one', 'shuffle']
      const idx = order.indexOf(get().repeatMode)
      set({ repeatMode: order[(idx + 1) % order.length] ?? 'list' })
      persistStateNow()
    },

    setImmersiveOpen: (immersiveOpen) => {
      set({ immersiveOpen })
      persistStateNow()
    },
    setPlaylistDrawerOpen: (playlistDrawerOpen) => set({ playlistDrawerOpen }),
    setFloatingLyricsOpen: (floatingLyricsOpen) => {
      set({ floatingLyricsOpen })
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(
          FLOATING_LYRICS_STORAGE_KEY,
          floatingLyricsOpen ? '1' : '0',
        )
      }
    },
    patchTrackPreference: (songId, patch) => {
      set((prev) => ({
        tracks: prev.tracks.map((track) =>
          track.id === songId
            ? {
                ...track,
                ...(patch.isFavorite !== undefined
                  ? { isFavorite: patch.isFavorite }
                  : {}),
                ...(patch.rating !== undefined ? { rating: patch.rating } : {}),
              }
            : track,
        ),
      }))
      persistFullSessionNow()
    },
    patchTrackMetadata: (songId, patch) => {
      set((prev) => {
        let changed = false
        const nextTracks = prev.tracks.map((track) => {
          if (track.id !== songId) return track
          changed = true
          return {
            ...track,
            ...(patch.title?.trim() ? { title: patch.title.trim() } : {}),
            ...(patch.artist !== undefined
              ? { artist: patch.artist.trim() }
              : {}),
            ...(patch.album !== undefined ? { album: patch.album } : {}),
          }
        })
        return changed ? { tracks: nextTracks } : prev
      })
      persistFullSessionNow()
    },
    enterScrapePreviewPlayback: (previewTrack) => {
      const state = get()
      const current =
        state.currentIndex >= 0 && state.currentIndex < state.tracks.length
          ? state.tracks[state.currentIndex]
          : null
      const wasSameTrack = current?.id === previewTrack.id
      const snapshot: ScrapePreviewPlaybackSnapshot = {
        wasSameTrack,
        tracks: state.tracks,
        currentIndex: state.currentIndex,
        playlistLabel: state.playlistLabel,
        playlistContext: state.playlistContext,
        positionSeconds: state.positionSeconds,
        durationSeconds: state.durationSeconds,
        isPlaying: state.isPlaying,
        repeatMode: state.repeatMode,
        immersiveOpen: state.immersiveOpen,
      }

      if (wasSameTrack) {
        set({
          scrapePreviewActive: true,
          scrapePreviewSuppressStats: false,
          repeatMode: 'one',
          isPlaying: true,
          immersiveOpen: true,
          playlistDrawerOpen: false,
        })
      } else {
        const nextSeq = (state.seekRequest?.seq ?? 0) + 1
        set({
          scrapePreviewActive: true,
          scrapePreviewSuppressStats: true,
          tracks: [previewTrack],
          currentIndex: 0,
          playlistLabel: '刮削预览试听',
          playlistContext: { kind: 'library', key: 'scrape-preview' },
          positionSeconds: 0,
          durationSeconds: previewTrack.durationSeconds ?? 0,
          isPlaying: true,
          repeatMode: 'one',
          seekRequest: { seq: nextSeq, seconds: 0 },
          immersiveOpen: true,
          playlistDrawerOpen: false,
        })
      }
      return snapshot
    },
    exitScrapePreviewPlayback: (snapshot) => {
      if (snapshot.wasSameTrack) {
        set({
          scrapePreviewActive: false,
          scrapePreviewSuppressStats: false,
          repeatMode: snapshot.repeatMode,
          immersiveOpen: snapshot.immersiveOpen,
        })
        persistStateNow()
        return
      }
      const hasRestoreTrack =
        snapshot.currentIndex >= 0 &&
        snapshot.currentIndex < snapshot.tracks.length
      const nextSeq = (get().seekRequest?.seq ?? 0) + 1
      set({
        scrapePreviewActive: false,
        scrapePreviewSuppressStats: false,
        tracks: snapshot.tracks,
        currentIndex: snapshot.currentIndex,
        playlistLabel: snapshot.playlistLabel,
        playlistContext: snapshot.playlistContext,
        positionSeconds: snapshot.positionSeconds,
        durationSeconds: snapshot.durationSeconds,
        isPlaying: snapshot.isPlaying,
        repeatMode: snapshot.repeatMode,
        immersiveOpen: snapshot.immersiveOpen,
        seekRequest:
          hasRestoreTrack && snapshot.positionSeconds > 0
            ? { seq: nextSeq, seconds: snapshot.positionSeconds }
            : null,
      })
      persistFullSessionNow()
    },
  }
})

// 页面刷新或标签页隐藏前强制刷盘一次精确播放进度（仅写百字节轻量化键）
if (typeof window !== 'undefined') {
  const flushOnLeave = () => {
    const state = usePlayerStore.getState()
    if (state.scrapePreviewActive) return
    savePersistedPlayerLightweightState(snapshotFromState(state))
  }
  window.addEventListener('pagehide', flushOnLeave)
  window.addEventListener('beforeunload', flushOnLeave)
}
