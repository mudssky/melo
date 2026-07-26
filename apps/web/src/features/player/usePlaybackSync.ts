import { useEffect, useRef } from 'react'

import {
  fetchPlayerStatus,
  mutePlayer,
  nextTrack,
  pausePlayer,
  playPlayer,
  prevTrack,
  seekPlayer,
  setPlayerMode,
  setVolume,
  skipNextTrack,
  skipPrevTrack,
  togglePlayer,
  unmutePlayer,
} from '@/api/player'
import type { PlayerSnapshot } from '@/api/types'
import { connectPlayerWs } from '@/api/ws'
import { usePlaybackStore } from '@/stores/playbackStore'
import { localAudioController } from './localAudio'

/** WS 断开后的 HTTP 轮询间隔（毫秒）。 */
export const POLL_INTERVAL_MS = 3_000

/**
 * 将 JSON 文本解析为 PlayerSnapshot；失败返回 null。
 *
 * @param raw WS 文本帧
 * @returns 快照或 null
 */
export function parsePlayerSnapshotMessage(raw: string): PlayerSnapshot | null {
  try {
    const data = JSON.parse(raw) as unknown
    if (!data || typeof data !== 'object') {
      return null
    }
    const snapshot = data as PlayerSnapshot
    if (typeof snapshot.playback_state !== 'string') {
      return null
    }
    if (typeof snapshot.version !== 'number') {
      return null
    }
    return snapshot
  } catch {
    return null
  }
}

/**
 * 统一执行播放控制命令：成功则 applySnapshot，失败写入 lastCommandError。
 *
 * @param command 返回权威快照的异步命令
 * @returns 成功时的快照；失败 null
 */
export async function runPlayerCommand(
  command: () => Promise<PlayerSnapshot>,
): Promise<PlayerSnapshot | null> {
  const { applySnapshot, setLastCommandError } = usePlaybackStore.getState()
  try {
    const snapshot = await command()
    applySnapshot(snapshot)
    return snapshot
  } catch (error) {
    const message = error instanceof Error ? error.message : '播放器命令失败'
    setLastCommandError(message)
    return null
  }
}

/**
 * 当前是否为浏览器 local 出声模式。
 *
 * @returns 是否 local
 */
function isLocalMode(): boolean {
  return usePlaybackStore.getState().mode === 'local'
}

/**
 * 切换播放/暂停；local 模式驱动 HTMLAudioElement。
 *
 * @returns 命令结果快照；local 模式返回当前快照
 */
export async function commandToggle(): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    try {
      const store = usePlaybackStore.getState()
      const songId = store.snapshot.current_song?.song_id
      if (songId != null && localAudioController.getLoadedSongId() !== songId) {
        localAudioController.loadSong(songId, false)
      }
      await localAudioController.toggle()
      store.armLocalPositionGuard()
      store.setLastCommandError(null)
      return store.snapshot
    } catch (error) {
      const message = error instanceof Error ? error.message : '本地播放失败'
      usePlaybackStore.getState().setLastCommandError(message)
      return null
    }
  }
  return runPlayerCommand(() => togglePlayer())
}

/**
 * 播放；local 模式驱动 HTMLAudioElement。
 *
 * @returns 命令结果快照
 */
export async function commandPlay(): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    try {
      const store = usePlaybackStore.getState()
      const songId = store.snapshot.current_song?.song_id
      if (songId != null) {
        await localAudioController.loadAndPlay(songId)
      } else {
        await localAudioController.play()
      }
      store.armLocalPositionGuard()
      store.setLastCommandError(null)
      return store.snapshot
    } catch (error) {
      const message = error instanceof Error ? error.message : '本地播放失败'
      usePlaybackStore.getState().setLastCommandError(message)
      return null
    }
  }
  return runPlayerCommand(() => playPlayer())
}

/**
 * 暂停；local 模式驱动 HTMLAudioElement。
 *
 * @returns 命令结果快照
 */
export async function commandPause(): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    localAudioController.pause()
    usePlaybackStore.getState().setLastCommandError(null)
    return usePlaybackStore.getState().snapshot
  }
  return runPlayerCommand(() => pausePlayer())
}

/**
 * 下一首：daemon 推进队列；浏览器模式再用 stream 出声。
 *
 * @returns 命令结果快照
 */
export async function commandNext(): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    localAudioController.prepareFromUserGesture()
    try {
      // 只推进队列 current，不让 mpv 抢声；再由浏览器 stream 播放
      const snapshot = await skipNextTrack()
      const store = usePlaybackStore.getState()
      store.applySnapshot(snapshot)
      store.armLocalPositionGuard()
      const songId = snapshot.current_song?.song_id
      if (songId != null) {
        await localAudioController.loadAndPlay(songId)
      }
      store.setLastCommandError(null)
      return snapshot
    } catch (error) {
      const message = error instanceof Error ? error.message : '下一首失败'
      usePlaybackStore.getState().setLastCommandError(message)
      return null
    }
  }
  return runPlayerCommand(() => nextTrack())
}

/**
 * 上一首：daemon 推进队列；浏览器模式再用 stream 出声。
 *
 * @returns 命令结果快照
 */
export async function commandPrev(): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    localAudioController.prepareFromUserGesture()
    try {
      const snapshot = await skipPrevTrack()
      const store = usePlaybackStore.getState()
      store.applySnapshot(snapshot)
      store.armLocalPositionGuard()
      const songId = snapshot.current_song?.song_id
      if (songId != null) {
        await localAudioController.loadAndPlay(songId)
      }
      store.setLastCommandError(null)
      return snapshot
    } catch (error) {
      const message = error instanceof Error ? error.message : '上一首失败'
      usePlaybackStore.getState().setLastCommandError(message)
      return null
    }
  }
  return runPlayerCommand(() => prevTrack())
}

/**
 * Seek 到绝对秒；local 模式写 HTMLAudioElement.currentTime。
 *
 * @param seconds 目标秒数
 * @returns 命令结果快照
 */
export async function commandSeek(
  seconds: number,
): Promise<PlayerSnapshot | null> {
  const target = Math.max(0, seconds)
  if (isLocalMode()) {
    localAudioController.seek(target)
    const store = usePlaybackStore.getState()
    store.armLocalPositionGuard()
    store.setLastCommandError(null)
    return store.snapshot
  }
  return runPlayerCommand(() => seekPlayer(target.toFixed(3)))
}

/**
 * 设置音量；local 模式同步 audio.volume，同时写 daemon 以保持快照一致。
 *
 * @param volumePercent 0–100
 * @returns 命令结果快照
 */
export async function commandVolume(
  volumePercent: number,
): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    localAudioController.setVolume(volumePercent)
  }
  return runPlayerCommand(() => setVolume(volumePercent))
}

/**
 * 切换静音；local 模式同步 audio.muted，同时写 daemon。
 *
 * @param muted 当前是否静音
 * @returns 命令结果快照
 */
export async function commandToggleMute(
  muted: boolean,
): Promise<PlayerSnapshot | null> {
  if (isLocalMode()) {
    localAudioController.setMuted(!muted)
  }
  return runPlayerCommand(() => (muted ? unmutePlayer() : mutePlayer()))
}

/**
 * Web 队列播放模式（单按钮）：列表循环 → 单曲循环 → 随机循环 → 列表循环。
 *
 * 产品取舍：不提供「顺序播完即停」。顺序停播有留存/完听边界上的道理，
 * 但 Web 主听感按连续听歌设计，三种都是循环语义。
 */
export type QueuePlayMode = 'list' | 'one' | 'shuffle'

/**
 * 从快照解析当前模式。
 * - shuffle 开 → 随机循环
 * - repeat one → 单曲循环
 * - 其余（含 daemon 的 off/all）→ 列表循环（Web 默认语义）
 *
 * @param repeatMode daemon repeat_mode
 * @param shuffleEnabled 是否随机
 * @returns 合并后的模式
 */
export function resolveQueuePlayMode(
  repeatMode: string,
  shuffleEnabled: boolean,
): QueuePlayMode {
  if (shuffleEnabled) {
    return 'shuffle'
  }
  if (repeatMode === 'one') {
    return 'one'
  }
  return 'list'
}

/**
 * 下一个队列播放模式。
 *
 * @param current 当前模式
 * @returns 下一模式
 */
export function nextQueuePlayMode(current: QueuePlayMode): QueuePlayMode {
  switch (current) {
    case 'list':
      return 'one'
    case 'one':
      return 'shuffle'
    case 'shuffle':
      return 'list'
    default: {
      const _exhaustive: never = current
      return _exhaustive
    }
  }
}

/**
 * 模式 → API（一次写 repeat + shuffle）。
 * 随机循环同时开 list 循环，避免随到队尾停住。
 *
 * @param mode 目标模式
 * @returns setPlayerMode 请求体
 */
export function queuePlayModeToApi(mode: QueuePlayMode): {
  repeat_mode: string
  shuffle_enabled: boolean
} {
  switch (mode) {
    case 'list':
      return { repeat_mode: 'all', shuffle_enabled: false }
    case 'one':
      return { repeat_mode: 'one', shuffle_enabled: false }
    case 'shuffle':
      return { repeat_mode: 'all', shuffle_enabled: true }
    default: {
      const _exhaustive: never = mode
      return _exhaustive
    }
  }
}

/**
 * 模式中文标签。
 *
 * @param mode 模式
 * @returns 文案
 */
export function queuePlayModeLabel(mode: QueuePlayMode): string {
  switch (mode) {
    case 'list':
      return '列表循环'
    case 'one':
      return '单曲循环'
    case 'shuffle':
      return '随机循环'
    default: {
      const _exhaustive: never = mode
      return _exhaustive
    }
  }
}

/**
 * 单按钮循环切换三种循环模式。
 *
 * @param repeatMode 当前 repeat
 * @param shuffleEnabled 当前 shuffle
 * @returns 命令结果快照
 */
export function commandCycleQueuePlayMode(
  repeatMode: string,
  shuffleEnabled: boolean,
) {
  const current = resolveQueuePlayMode(repeatMode, shuffleEnabled)
  const next = nextQueuePlayMode(current)
  return runPlayerCommand(() => setPlayerMode(queuePlayModeToApi(next)))
}

/**
 * 将 HTTP/WS 快照写入 store 并标记 session 已水合。
 * bootstrap 与后续推送共用；不触发任何出声命令。
 *
 * @param snapshot daemon 权威快照
 * @returns 无
 */
export function applyHydratedSnapshot(snapshot: PlayerSnapshot): void {
  const { applySnapshot, markSessionReady } = usePlaybackStore.getState()
  applySnapshot(snapshot)
  markSessionReady()
}

/**
 * 执行一次 HTTP bootstrap：拉 status → 写入完整 queue/current/modes。
 * 失败时仅在尚未 ready 时写入 sessionError（不调用 play）。
 *
 * @param fetchStatus 可注入的 status 拉取函数（测试用）
 * @returns 成功时的快照；失败返回 null
 */
export async function bootstrapPlayerSession(
  fetchStatus: () => Promise<PlayerSnapshot> = fetchPlayerStatus,
): Promise<PlayerSnapshot | null> {
  try {
    const snapshot = await fetchStatus()
    applyHydratedSnapshot(snapshot)
    return snapshot
  } catch (error) {
    const message =
      error instanceof Error && error.message
        ? error.message
        : '无法同步播放会话，请重试'
    usePlaybackStore.getState().markSessionError(message)
    return null
  }
}

/**
 * 订阅 WS + 3s 轮询降级，把权威快照写入 playbackStore。
 *
 * 规则：
 * - 挂载时先 HTTP bootstrap 一次（完整 queue/current/modes）
 * - WS 连通时以 WS 为权威，停止轮询
 * - WS 断开后启用 3s `/api/player/status` 轮询
 * - bootstrap **从不**调用 commandPlay / 隐式出声
 * - bootstrapRetryToken 变化时重试 HTTP bootstrap（不重建 WS）
 *
 * @returns 无
 */
export function usePlaybackSync(): void {
  const applySnapshot = usePlaybackStore((s) => s.applySnapshot)
  const setTransport = usePlaybackStore((s) => s.setTransport)
  const setWsConnected = usePlaybackStore((s) => s.setWsConnected)
  const markSessionReady = usePlaybackStore((s) => s.markSessionReady)
  const markSessionError = usePlaybackStore((s) => s.markSessionError)
  const bootstrapRetryToken = usePlaybackStore((s) => s.bootstrapRetryToken)

  const wsConnectedRef = useRef(false)

  // HTTP bootstrap / 重试：与 WS 生命周期解耦，避免重试时重建连接
  useEffect(() => {
    let disposed = false
    // 依赖 bootstrapRetryToken：requestBootstrapRetry 时重跑 HTTP bootstrap
    void bootstrapRetryToken

    const runBootstrap = async (): Promise<void> => {
      try {
        const snapshot = await fetchPlayerStatus()
        if (disposed) {
          return
        }
        applySnapshot(snapshot)
        markSessionReady()
        if (!wsConnectedRef.current) {
          setTransport('poll')
        }
      } catch (error) {
        if (disposed) {
          return
        }
        if (!wsConnectedRef.current) {
          setTransport('idle')
        }
        const message =
          error instanceof Error && error.message
            ? error.message
            : '无法同步播放会话，请重试'
        markSessionError(message)
      }
    }

    void runBootstrap()

    return () => {
      disposed = true
    }
  }, [
    applySnapshot,
    bootstrapRetryToken,
    markSessionError,
    markSessionReady,
    setTransport,
  ])

  useEffect(() => {
    let disposed = false
    let pollTimer: ReturnType<typeof setInterval> | null = null

    /**
     * 拉取一次 HTTP 状态并写入 store（WS 降级轮询用）。
     *
     * @returns 无
     */
    const pollOnce = async (): Promise<void> => {
      try {
        const snapshot = await fetchPlayerStatus()
        if (disposed) {
          return
        }
        applySnapshot(snapshot)
        markSessionReady()
        if (!wsConnectedRef.current) {
          setTransport('poll')
        }
      } catch {
        if (!disposed && !wsConnectedRef.current) {
          setTransport('idle')
        }
      }
    }

    /**
     * 开启轮询（已开则忽略）。
     *
     * @returns 无
     */
    const startPolling = (): void => {
      if (pollTimer !== null) {
        return
      }
      void pollOnce()
      pollTimer = setInterval(() => {
        void pollOnce()
      }, POLL_INTERVAL_MS)
    }

    /**
     * 停止轮询。
     *
     * @returns 无
     */
    const stopPolling = (): void => {
      if (pollTimer !== null) {
        clearInterval(pollTimer)
        pollTimer = null
      }
    }

    const session = connectPlayerWs({
      onOpen: () => {
        if (disposed) {
          return
        }
        wsConnectedRef.current = true
        setWsConnected(true)
        setTransport('ws')
        stopPolling()
      },
      onMessage: (raw) => {
        if (disposed) {
          return
        }
        const snapshot = parsePlayerSnapshotMessage(raw)
        if (snapshot) {
          applySnapshot(snapshot)
          markSessionReady()
          setTransport('ws')
        }
      },
      onClose: () => {
        if (disposed) {
          return
        }
        wsConnectedRef.current = false
        setWsConnected(false)
        startPolling()
      },
    })

    // 初始尚未 open 时先轮询兜底（与独立 bootstrap effect 并行；合并逻辑幂等）
    startPolling()

    return () => {
      disposed = true
      stopPolling()
      session.close()
      wsConnectedRef.current = false
      setWsConnected(false)
    }
  }, [applySnapshot, markSessionReady, setTransport, setWsConnected])
}
