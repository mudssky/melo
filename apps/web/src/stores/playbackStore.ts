import { create } from 'zustand'

import type { PlayerSnapshot } from '@/api/types'

/** 播放控制模式：remote=daemon 出声；local=浏览器 HTMLAudioElement 出声。 */
export type PlaybackMode = 'remote' | 'local'

/** 状态来源通道。 */
export type PlaybackTransport = 'ws' | 'poll' | 'idle'

/** localStorage 中记忆用户播放模式的键。 */
export const PLAYBACK_MODE_STORAGE_KEY = 'melo.playbackMode'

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
 */
export const usePlaybackStore = create<PlaybackStore>((set, get) => ({
  ...createInitialState(),

  applySnapshot: (snapshot) => {
    set({ snapshot, lastCommandError: null })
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
    writeStoredPlaybackMode(mode)
    set({ mode })
  },

  armLocalPositionGuard: (durationMs = 1500) => {
    set({ localPositionGuardUntilMs: Date.now() + durationMs })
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
