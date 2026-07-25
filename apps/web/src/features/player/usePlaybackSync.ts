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
      const songId = usePlaybackStore.getState().snapshot.current_song?.song_id
      if (songId != null) {
        localAudioController.loadSong(songId, false)
      }
      await localAudioController.toggle()
      usePlaybackStore.getState().setLastCommandError(null)
      return usePlaybackStore.getState().snapshot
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
      const songId = usePlaybackStore.getState().snapshot.current_song?.song_id
      if (songId != null) {
        localAudioController.loadSong(songId, false)
      }
      await localAudioController.play()
      usePlaybackStore.getState().setLastCommandError(null)
      return usePlaybackStore.getState().snapshot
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
 * 下一首：队列权威仍在 daemon；local 模式随后暂停 daemon 出声。
 *
 * @returns 命令结果快照
 */
export async function commandNext(): Promise<PlayerSnapshot | null> {
  const snapshot = await runPlayerCommand(() => nextTrack())
  if (snapshot && isLocalMode()) {
    // 让出 daemon 出声权，曲目切换由 useLocalAudio 根据 current_song 加载 stream
    void pausePlayer().catch(() => {
      // ignore
    })
    if (snapshot.current_song?.song_id != null) {
      localAudioController.loadSong(snapshot.current_song.song_id, true)
    }
  }
  return snapshot
}

/**
 * 上一首：队列权威仍在 daemon；local 模式随后暂停 daemon 出声。
 *
 * @returns 命令结果快照
 */
export async function commandPrev(): Promise<PlayerSnapshot | null> {
  const snapshot = await runPlayerCommand(() => prevTrack())
  if (snapshot && isLocalMode()) {
    void pausePlayer().catch(() => {
      // ignore
    })
    if (snapshot.current_song?.song_id != null) {
      localAudioController.loadSong(snapshot.current_song.song_id, true)
    }
  }
  return snapshot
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
    usePlaybackStore.getState().setLastCommandError(null)
    return usePlaybackStore.getState().snapshot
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
 * 循环切换 repeat 模式：off → all → one → off。
 *
 * @param current 当前模式
 * @returns 命令结果快照
 */
export function commandCycleRepeat(current: string) {
  const next = current === 'off' ? 'all' : current === 'all' ? 'one' : 'off'
  return runPlayerCommand(() => setPlayerMode({ repeat_mode: next }))
}

/**
 * 切换随机。
 *
 * @param enabled 当前是否开启
 * @returns 命令结果快照
 */
export function commandToggleShuffle(enabled: boolean) {
  return runPlayerCommand(() => setPlayerMode({ shuffle_enabled: !enabled }))
}

/**
 * 订阅 WS + 3s 轮询降级，把权威快照写入 playbackStore。
 *
 * 规则：
 * - 挂载时先 HTTP bootstrap 一次
 * - WS 连通时以 WS 为权威，停止轮询
 * - WS 断开后启用 3s `/api/player/status` 轮询
 *
 * @returns 无
 */
export function usePlaybackSync(): void {
  const applySnapshot = usePlaybackStore((s) => s.applySnapshot)
  const setTransport = usePlaybackStore((s) => s.setTransport)
  const setWsConnected = usePlaybackStore((s) => s.setWsConnected)

  const wsConnectedRef = useRef(false)

  useEffect(() => {
    let disposed = false
    let pollTimer: ReturnType<typeof setInterval> | null = null

    /**
     * 拉取一次 HTTP 状态并写入 store。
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

    // 首屏立即同步
    void pollOnce()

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

    // 初始尚未 open 时先轮询兜底
    startPolling()

    return () => {
      disposed = true
      stopPolling()
      session.close()
      wsConnectedRef.current = false
      setWsConnected(false)
    }
  }, [applySnapshot, setTransport, setWsConnected])
}
