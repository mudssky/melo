import { create } from 'zustand'
import { isTauriDesktop, type StreamQuality } from '../../api/client'

export type OutputTarget = 'browser' | 'daemon'
export type RepeatMode = 'list' | 'one' | 'shuffle'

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
}

interface PlayerStoreState {
  /** 出声通道：Web 浏览器默认 `browser` 前端本地播放，Tauri 桌面端默认 `daemon` 纯 Rust 音频引擎。 */
  outputTarget: OutputTarget
  /** 远程流媒体音质档位：Web 默认 `balanced`（192k AAC 省流快起播），桌面端默认 `original`（原文件无损）。 */
  streamQuality: StreamQuality
  /** 当前播放列表来源名称（如「全部歌曲」或「歌单 · 夏日精选」）。 */
  playlistLabel: string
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

  setOutputTarget: (target: OutputTarget) => void
  setStreamQuality: (quality: StreamQuality) => void
  playFromList: (
    tracks: PlayableTrack[],
    startIndex: number,
    label: string,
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
}

const OUTPUT_STORAGE_KEY = 'melo.v2.outputTarget'
const QUALITY_STORAGE_KEY = 'melo.v2.streamQuality'
const FLOATING_LYRICS_STORAGE_KEY = 'melo.v2.floatingLyricsOpen'

function resolveInitialFloatingLyricsOpen(): boolean {
  if (typeof window === 'undefined') return false
  return window.localStorage.getItem(FLOATING_LYRICS_STORAGE_KEY) === '1'
}

/**
 * 读取默认出声目标：Tauri 桌面端默认直连本地纯 Rust `daemon`，浏览器 Web 默认前端 `browser` 播放。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `OutputTarget`：默认出声模式
 */
function resolveInitialOutputTarget(): OutputTarget {
  if (typeof window !== 'undefined') {
    const saved = window.localStorage.getItem(OUTPUT_STORAGE_KEY)
    if (saved === 'browser' || saved === 'daemon') {
      return saved
    }
  }
  return isTauriDesktop() ? 'daemon' : 'browser'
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

export const usePlayerStore = create<PlayerStoreState>((set, get) => ({
  outputTarget: resolveInitialOutputTarget(),
  streamQuality: resolveInitialStreamQuality(),
  playlistLabel: '全部歌曲',
  tracks: [],
  currentIndex: -1,
  isPlaying: false,
  positionSeconds: 0,
  durationSeconds: 0,
  volume: 82,
  muted: false,
  repeatMode: 'list',
  seekRequest: null,
  immersiveOpen: false,
  playlistDrawerOpen: false,
  floatingLyricsOpen: resolveInitialFloatingLyricsOpen(),

  setOutputTarget: (outputTarget) => {
    set({ outputTarget, isPlaying: false })
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(OUTPUT_STORAGE_KEY, outputTarget)
    }
  },

  setStreamQuality: (streamQuality) => {
    set({ streamQuality })
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(QUALITY_STORAGE_KEY, streamQuality)
    }
  },

  playFromList: (tracks, startIndex, label) => {
    if (tracks.length === 0) return
    const clamped = Math.max(0, Math.min(startIndex, tracks.length - 1))
    const target = tracks[clamped]
    set({
      tracks: [...tracks],
      currentIndex: clamped,
      playlistLabel: label,
      isPlaying: true,
      positionSeconds: 0,
      durationSeconds: target?.durationSeconds ?? 0,
    })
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
      return
    }
    const nextTracks = [...tracks]
    const insertAt = Math.min(currentIndex + 1, nextTracks.length)
    nextTracks.splice(insertAt, 0, track)
    set({ tracks: nextTracks })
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
      return
    }
    let nextIndex = currentIndex
    if (index < currentIndex) {
      nextIndex = currentIndex - 1
    } else if (index === currentIndex) {
      nextIndex = Math.min(index, nextTracks.length - 1)
    }
    set({ tracks: nextTracks, currentIndex: nextIndex })
  },

  clearPlaylist: () => {
    set({
      tracks: [],
      currentIndex: -1,
      isPlaying: false,
      positionSeconds: 0,
      durationSeconds: 0,
    })
  },

  togglePlay: () => {
    const { tracks, currentIndex, isPlaying } = get()
    if (tracks.length === 0) return
    if (currentIndex < 0) {
      set({ currentIndex: 0, isPlaying: true })
      return
    }
    set({ isPlaying: !isPlaying })
  },

  setPlaying: (isPlaying) => set({ isPlaying }),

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
  },

  seekTo: (seconds) => {
    const clamped = Math.max(0, seconds)
    const nextSeq = (get().seekRequest?.seq ?? 0) + 1
    set({
      positionSeconds: clamped,
      seekRequest: { seq: nextSeq, seconds: clamped },
    })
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
  },

  setVolume: (volume) => {
    set({
      volume: Math.max(0, Math.min(100, Math.round(volume))),
      muted: false,
    })
  },

  toggleMute: () => set((prev) => ({ muted: !prev.muted })),

  cycleRepeatMode: () => {
    const order: RepeatMode[] = ['list', 'one', 'shuffle']
    const idx = order.indexOf(get().repeatMode)
    set({ repeatMode: order[(idx + 1) % order.length] ?? 'list' })
  },

  setImmersiveOpen: (immersiveOpen) => set({ immersiveOpen }),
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
  patchTrackPreference: (songId, patch) =>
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
    })),
}))
