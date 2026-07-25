import { create } from 'zustand'

import type { PlayerSnapshot } from '@/api/types'

/** 播放控制模式：一期仅 remote（daemon 出声）。 */
export type PlaybackMode = 'remote' | 'local'

/** 状态来源通道。 */
export type PlaybackTransport = 'ws' | 'poll' | 'idle'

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

type PlaybackStoreState = {
  /** remote | local；一期固定 remote。 */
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
   * 切换播放模式占位（local 一期不实现解码）。
   *
   * @param mode 目标模式
   * @returns 无
   */
  setMode: (mode: PlaybackMode) => void
  /**
   * 重置为初始状态（测试用）。
   *
   * @returns 无
   */
  reset: () => void
}

export type PlaybackStore = PlaybackStoreState & PlaybackStoreActions

const initialState: PlaybackStoreState = {
  mode: 'remote',
  snapshot: EMPTY_SNAPSHOT,
  transport: 'idle',
  wsConnected: false,
  queueOpen: false,
  seekPreviewSeconds: null,
  lastCommandError: null,
}

/**
 * 全局播放状态 store。
 *
 * 设计约束：业务字段只接受 WS/HTTP 权威快照；本地仅保留 UI 瞬态（seek 预览、面板开关）。
 */
export const usePlaybackStore = create<PlaybackStore>((set, get) => ({
  ...initialState,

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
    set({ mode })
  },

  reset: () => {
    set({ ...initialState, snapshot: { ...EMPTY_SNAPSHOT } })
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
