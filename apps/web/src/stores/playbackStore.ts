import { create } from 'zustand'

import type { PlayerSnapshot } from '@/api/types'
import { localAudioController } from '@/features/player/localAudio'

/** 播放控制模式：remote=daemon 出声；local=浏览器 HTMLAudioElement 出声。 */
export type PlaybackMode = 'remote' | 'local'

/** 状态来源通道。 */
export type PlaybackTransport = 'ws' | 'poll' | 'idle'

/** 首屏 session 水合阶段：loading→ready/error。 */
export type SessionPhase = 'loading' | 'ready' | 'error'

/** localStorage 中记忆用户播放模式的键。 */
export const PLAYBACK_MODE_STORAGE_KEY = 'melo.playbackMode'

/** local 命令后默认保护窗（毫秒），避免陈旧 position 回写。 */
export const LOCAL_POSITION_GUARD_MS = 1_500

/** 空闲默认快照，避免 UI 对 null 分支爆炸。 */
export const EMPTY_SNAPSHOT: PlayerSnapshot = {
  backend_name: 'unknown',
  has_next: false,
  has_prev: false,
  muted: false,
  playback_state: 'idle',
  queue_len: 0,
  queue_preview: [],
  repeat_mode: 'off',
  shuffle_enabled: false,
  version: 0,
  volume_percent: 100,
}

/**
 * 从 localStorage 读取播放模式；非法或不可用时回退 local。
 *
 * @returns 播放模式
 */
export function readStoredPlaybackMode(): PlaybackMode {
  if (typeof localStorage === 'undefined') {
    return 'local'
  }
  try {
    const raw = localStorage.getItem(PLAYBACK_MODE_STORAGE_KEY)
    if (raw === 'remote' || raw === 'local') {
      return raw
    }
  } catch {
    // 隐私模式等
  }
  return 'local'
}

/**
 * 持久化播放模式。
 *
 * @param mode 目标模式
 * @returns 无
 */
export function writeStoredPlaybackMode(mode: PlaybackMode): void {
  if (typeof localStorage === 'undefined') {
    return
  }
  try {
    localStorage.setItem(PLAYBACK_MODE_STORAGE_KEY, mode)
  } catch {
    // 忽略写入失败
  }
}

/**
 * 合并入站快照的选项。
 */
export type MergeSnapshotOptions = {
  /** 当前出声模式。 */
  mode: PlaybackMode
  /** local 命令保护窗截止时间戳；null 表示未武装。 */
  localPositionGuardUntilMs: number | null
  /** 当前墙钟毫秒。 */
  nowMs: number
}

/**
 * 合并 daemon/WS 入站快照与本地缓存。
 *
 * 规则：
 * 1. version 严格小于本地 → 丢弃（防陈旧帧覆盖命令结果）
 * 2. local 模式且同曲 → 忽略入站 position（进度权威是 HTMLAudio）
 * 3. 保护窗内且同曲 → 同样保留本地 position（防 seek/切歌后回跳）
 * 4. 其余字段（queue / current_song / modes / volume）始终采用入站权威
 *
 * @param previous 本地已缓存快照
 * @param incoming 入站快照
 * @param options 合并选项
 * @returns 合并后快照；`null` 表示应整帧丢弃
 */
export function mergeIncomingSnapshot(
  previous: PlayerSnapshot,
  incoming: PlayerSnapshot,
  options: MergeSnapshotOptions,
): PlayerSnapshot | null {
  if (incoming.version < previous.version) {
    return null
  }

  const sameSong =
    previous.current_song?.song_id != null &&
    previous.current_song.song_id === incoming.current_song?.song_id

  const guardActive =
    options.localPositionGuardUntilMs != null &&
    options.nowMs < options.localPositionGuardUntilMs

  const preservePosition = sameSong && (options.mode === 'local' || guardActive)

  if (!preservePosition) {
    return incoming
  }

  return {
    ...incoming,
    // exactOptionalPropertyTypes：用 null 代替 undefined
    position_seconds: previous.position_seconds ?? null,
    position_fraction: previous.position_fraction ?? null,
  }
}

type PlaybackStoreState = {
  /** remote | local。 */
  mode: PlaybackMode
  /** 权威播放快照（仅 WS/HTTP 写入）。 */
  snapshot: PlayerSnapshot
  /** 当前生效的同步通道。 */
  transport: PlaybackTransport
  /** WebSocket 是否已连接。 */
  wsConnected: boolean
  /** 队列面板是否展开。 */
  queueOpen: boolean
  /**
   * 拖拽 seek 时的本地预览秒数；
   * 非 null 时 SeekBar 优先展示该值，松手后清空并由 HTTP 权威覆盖。
   */
  seekPreviewSeconds: number | null
  /** 最近一次命令错误文案（展示用，不改权威状态）。 */
  lastCommandError: string | null
  /**
   * local 模式下最近一次本地 seek/播放操作的时间戳；
   * 用于忽略短暂陈旧 daemon position 对 UI 的回跳（display 侧主要靠 localAudio）。
   */
  localPositionGuardUntilMs: number | null
  /**
   * 首屏/刷新后是否已拿到 daemon session 快照。
   * loading：同步中；ready：已对齐；error：bootstrap 失败可重试。
   */
  sessionPhase: SessionPhase
  /** bootstrap 失败文案；ready 时为 null。 */
  sessionError: string | null
  /**
   * 递增触发 usePlaybackSync 重新 HTTP bootstrap（不重连 WS 全套）。
   */
  bootstrapRetryToken: number
}

type PlaybackStoreActions = {
  /**
   * 用权威快照覆盖本地状态（WS 或 HTTP 响应）。
   *
   * @param snapshot daemon 返回的快照
   * @returns 无
   */
  applySnapshot: (snapshot: PlayerSnapshot) => void
  /**
   * 设置同步通道标记。
   *
   * @param transport 通道
   * @returns 无
   */
  setTransport: (transport: PlaybackTransport) => void
  /**
   * 设置 WS 连接态。
   *
   * @param connected 是否已连接
   * @returns 无
   */
  setWsConnected: (connected: boolean) => void
  /**
   * 展开/收起队列面板。
   *
   * @param open 是否打开；省略则切换
   * @returns 无
   */
  setQueueOpen: (open?: boolean) => void
  /**
   * 设置 seek 拖拽预览。
   *
   * @param seconds 预览秒数；null 表示结束预览
   * @returns 无
   */
  setSeekPreviewSeconds: (seconds: number | null) => void
  /**
   * 记录命令失败信息。
   *
   * @param message 错误文案；null 清除
   * @returns 无
   */
  setLastCommandError: (message: string | null) => void
  /**
   * 切换播放出声模式并持久化。
   *
   * local→remote：把浏览器进度写入 snapshot，并 pause 本地 audio，避免双声与进度归零。
   * remote→local：若服务器正在播，接续 loadAndPlay + seek，避免静默断层。
   *
   * @param mode 目标模式
   * @returns 无
   */
  setMode: (mode: PlaybackMode) => void
  /**
   * 标记 local 操作后的短暂保护窗，避免陈旧快照回跳观感。
   *
   * @param durationMs 保护时长
   * @returns 无
   */
  armLocalPositionGuard: (durationMs?: number) => void
  /**
   * 标记 session 已与 daemon 对齐（HTTP 或 WS 任一成功即可）。
   *
   * @returns 无
   */
  markSessionReady: () => void
  /**
   * 标记 bootstrap 失败（仅在尚未 ready 时展示错误态）。
   *
   * @param message 错误文案
   * @returns 无
   */
  markSessionError: (message: string) => void
  /**
   * 请求重新 bootstrap：清空错误并递增 retry token。
   *
   * @returns 无
   */
  requestBootstrapRetry: () => void
  /**
   * 重置为初始状态（测试用）；模式回到默认 local 且清 storage 键由测试自行 clear。
   *
   * @returns 无
   */
  reset: () => void
}

export type PlaybackStore = PlaybackStoreState & PlaybackStoreActions

const initialState: PlaybackStoreState = {
  mode: 'local',
  snapshot: EMPTY_SNAPSHOT,
  transport: 'idle',
  wsConnected: false,
  queueOpen: false,
  seekPreviewSeconds: null,
  lastCommandError: null,
  localPositionGuardUntilMs: null,
  sessionPhase: 'loading',
  sessionError: null,
  bootstrapRetryToken: 0,
}

/**
 * 创建 store 初始 mode：优先 storage，否则 local。
 *
 * @returns 初始状态
 */
function createInitialState(): PlaybackStoreState {
  return {
    ...initialState,
    mode: readStoredPlaybackMode(),
    snapshot: { ...EMPTY_SNAPSHOT },
  }
}

/**
 * 全局播放状态 store。
 *
 * 设计约束：业务字段只接受 WS/HTTP 权威快照；本地仅保留 UI 瞬态（seek 预览、面板开关、mode）。
 * local 进度权威在 HTMLAudio；applySnapshot 会按模式/保护窗合并 position。
 */
export const usePlaybackStore = create<PlaybackStore>((set, get) => ({
  ...createInitialState(),

  applySnapshot: (snapshot) => {
    const state = get()
    const merged = mergeIncomingSnapshot(state.snapshot, snapshot, {
      mode: state.mode,
      localPositionGuardUntilMs: state.localPositionGuardUntilMs,
      nowMs: Date.now(),
    })
    if (!merged) {
      return
    }
    set({ snapshot: merged, lastCommandError: null })
  },

  setTransport: (transport) => {
    set({ transport })
  },

  setWsConnected: (connected) => {
    set({ wsConnected: connected })
  },

  setQueueOpen: (open) => {
    const next = open === undefined ? !get().queueOpen : open
    set({ queueOpen: next })
  },

  setSeekPreviewSeconds: (seconds) => {
    set({ seekPreviewSeconds: seconds })
  },

  setLastCommandError: (message) => {
    set({ lastCommandError: message })
  },

  setMode: (mode) => {
    const current = get()
    if (current.mode === mode) {
      writeStoredPlaybackMode(mode)
      set({ mode })
      return
    }

    writeStoredPlaybackMode(mode)

    // local → remote：带上浏览器进度，停掉本地出声，避免双声与进度跳零
    if (current.mode === 'local' && mode === 'remote') {
      const position = localAudioController.getPosition()
      const duration = getDurationSeconds(current.snapshot)
      const positionFraction =
        duration > 0
          ? Math.min(1, Math.max(0, position / duration))
          : (current.snapshot.position_fraction ?? null)
      localAudioController.pause()
      set({
        mode,
        snapshot: {
          ...current.snapshot,
          position_seconds: position,
          position_fraction: positionFraction,
        },
        localPositionGuardUntilMs: Date.now() + LOCAL_POSITION_GUARD_MS,
      })
      return
    }

    // remote → local：若服务器在播则接续浏览器出声
    if (current.mode === 'remote' && mode === 'local') {
      set({ mode })
      const songId = current.snapshot.current_song?.song_id
      const shouldPlay = current.snapshot.playback_state === 'playing'
      const position = getPositionSeconds(current.snapshot)
      if (songId != null) {
        if (shouldPlay) {
          localAudioController.prepareFromUserGesture()
          void localAudioController.loadAndPlay(songId).then(() => {
            localAudioController.seek(position)
          })
        } else {
          localAudioController.loadSong(songId, false)
          localAudioController.seek(position)
        }
      }
      return
    }

    set({ mode })
  },

  armLocalPositionGuard: (durationMs = LOCAL_POSITION_GUARD_MS) => {
    set({ localPositionGuardUntilMs: Date.now() + durationMs })
  },
  markSessionReady: () => {
    set({ sessionPhase: 'ready', sessionError: null })
  },

  markSessionError: (message) => {
    // 已成功水合后的后台 poll 失败不降级成错误空态
    if (get().sessionPhase === 'ready') {
      return
    }
    set({ sessionPhase: 'error', sessionError: message })
  },

  requestBootstrapRetry: () => {
    set((state) => ({
      bootstrapRetryToken: state.bootstrapRetryToken + 1,
      sessionPhase: 'loading',
      sessionError: null,
    }))
  },

  reset: () => {
    set({
      ...initialState,
      mode: 'local',
      snapshot: { ...EMPTY_SNAPSHOT },
      localPositionGuardUntilMs: null,
    })
  },
}))

/**
 * 从快照推导当前进度秒数。
 *
 * @param snapshot 播放快照
 * @returns 秒数，缺省 0
 */
export function getPositionSeconds(snapshot: PlayerSnapshot): number {
  return snapshot.position_seconds ?? 0
}

/**
 * 从快照推导曲目时长秒数。
 *
 * @param snapshot 播放快照
 * @returns 秒数，缺省 0
 */
export function getDurationSeconds(snapshot: PlayerSnapshot): number {
  const fromSong = snapshot.current_song?.duration_seconds
  if (typeof fromSong === 'number' && fromSong > 0) {
    return fromSong
  }
  const position = getPositionSeconds(snapshot)
  const fraction = snapshot.position_fraction
  if (
    typeof fraction === 'number' &&
    fraction > 0 &&
    Number.isFinite(fraction) &&
    position > 0
  ) {
    return position / fraction
  }
  return 0
}

/**
 * 判断快照是否为空会话（无队列且无当前曲）。
 *
 * @param snapshot 播放快照
 * @returns 是否空会话
 */
export function isEmptyPlayerSession(snapshot: PlayerSnapshot): boolean {
  const noCurrent =
    snapshot.current_song == null || snapshot.current_song.song_id == null
  return snapshot.queue_len === 0 && noCurrent
}

/**
 * local 模式 bootstrap/恢复时是否允许隐式 autoplay。
 * 契约：永远 false；出声只来自用户手势驱动的 playNow/toggle/next/prev。
 *
 * @returns 恒为 false
 */
export function shouldAutoplayOnSessionRestore(): false {
  return false
}

/**
 * 队列空态/同步中文案。
 *
 * @param phase session 水合阶段
 * @param isEmpty 是否空队列会话
 * @returns 展示文案；有内容时返回 null
 */
export function resolveQueueEmptyMessage(
  phase: SessionPhase,
  isEmpty: boolean,
): string | null {
  if (phase === 'loading') {
    return '正在同步上次会话…'
  }
  if (phase === 'error') {
    return null
  }
  if (isEmpty) {
    return '队列为空 · 从曲库添加歌曲开始播放'
  }
  return null
}
