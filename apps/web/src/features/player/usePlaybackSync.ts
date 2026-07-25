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
 * 切换播放/暂停（remote 模式）。
 *
 * @returns 命令结果快照
 */
export function commandToggle() {
  return runPlayerCommand(() => togglePlayer())
}

/**
 * 播放。
 *
 * @returns 命令结果快照
 */
export function commandPlay() {
  return runPlayerCommand(() => playPlayer())
}

/**
 * 暂停。
 *
 * @returns 命令结果快照
 */
export function commandPause() {
  return runPlayerCommand(() => pausePlayer())
}

/**
 * 下一首。
 *
 * @returns 命令结果快照
 */
export function commandNext() {
  return runPlayerCommand(() => nextTrack())
}

/**
 * 上一首。
 *
 * @returns 命令结果快照
 */
export function commandPrev() {
  return runPlayerCommand(() => prevTrack())
}

/**
 * Seek 到绝对秒。
 *
 * @param seconds 目标秒数
 * @returns 命令结果快照
 */
export function commandSeek(seconds: number) {
  const target = Math.max(0, seconds)
  return runPlayerCommand(() => seekPlayer(target.toFixed(3)))
}

/**
 * 设置音量。
 *
 * @param volumePercent 0–100
 * @returns 命令结果快照
 */
export function commandVolume(volumePercent: number) {
  return runPlayerCommand(() => setVolume(volumePercent))
}

/**
 * 切换静音。
 *
 * @param muted 当前是否静音
 * @returns 命令结果快照
 */
export function commandToggleMute(muted: boolean) {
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
