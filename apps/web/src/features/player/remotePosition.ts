import type { PlayerSnapshot } from '@/api/types'
import { getDurationSeconds, getPositionSeconds } from '@/stores/playbackStore'

/**
 * remote 进度时钟：用快照锚点 + 本地墙钟在两次稀疏推送之间插值。
 *
 * 设计意图：即使 WS 十几秒才来一帧，UI 仍能按秒前进；新快照到达时校正漂移。
 */
export type RemotePositionClock = {
  /** 锚点进度（秒）。 */
  anchorSeconds: number
  /** 锚点对应的 performance/Date 毫秒。 */
  anchorAtMs: number
  /** 锚点时是否在播放。 */
  playing: boolean
  /** 对应快照 version，便于调试。 */
  snapshotVersion: number
}

/**
 * 从播放器快照构造进度时钟。
 *
 * @param snapshot 权威快照
 * @param nowMs 当前时间毫秒
 * @returns 新时钟
 */
export function clockFromSnapshot(
  snapshot: PlayerSnapshot,
  nowMs: number,
): RemotePositionClock {
  return {
    anchorSeconds: getPositionSeconds(snapshot),
    anchorAtMs: nowMs,
    playing: snapshot.playback_state === 'playing',
    snapshotVersion: snapshot.version,
  }
}

/**
 * 计算 remote 模式下应展示的进度秒数。
 *
 * @param clock 进度时钟
 * @param nowMs 当前时间毫秒
 * @param durationSeconds 曲目时长；>0 时用于钳制
 * @returns 展示用秒数
 */
export function displayRemotePosition(
  clock: RemotePositionClock,
  nowMs: number,
  durationSeconds = 0,
): number {
  let seconds = clock.anchorSeconds
  if (clock.playing) {
    const elapsed = Math.max(0, (nowMs - clock.anchorAtMs) / 1000)
    seconds = clock.anchorSeconds + elapsed
  }
  if (durationSeconds > 0) {
    seconds = Math.min(seconds, durationSeconds)
  }
  return Math.max(0, seconds)
}

/**
 * 便捷：从快照直接算某一时刻的展示进度（无状态场景/单测）。
 *
 * @param snapshot 快照
 * @param anchorAtMs 快照到达时间
 * @param nowMs 当前时间
 * @returns 展示秒数
 */
export function interpolateSnapshotPosition(
  snapshot: PlayerSnapshot,
  anchorAtMs: number,
  nowMs: number,
): number {
  const clock = clockFromSnapshot(snapshot, anchorAtMs)
  return displayRemotePosition(clock, nowMs, getDurationSeconds(snapshot))
}
