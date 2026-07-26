import { apiGet, apiPost } from './client'
import type { PlayerSnapshot } from './types'

/**
 * 拉取当前播放器状态快照。
 *
 * @returns 解包后的 PlayerSnapshot
 */
export async function fetchPlayerStatus(): Promise<PlayerSnapshot> {
  return apiGet<PlayerSnapshot>('/api/player/status')
}

/**
 * 开始播放。
 *
 * @returns 更新后的快照
 */
export async function playPlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/play')
}

/**
 * 暂停播放。
 *
 * @returns 更新后的快照
 */
export async function pausePlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/pause')
}

/**
 * 切换播放/暂停。
 *
 * @returns 更新后的快照
 */
export async function togglePlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/toggle')
}

/**
 * 停止播放。
 *
 * @returns 更新后的快照
 */
export async function stopPlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/stop')
}

/**
 * 下一首。
 *
 * @returns 更新后的快照
 */
export async function nextTrack(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/next')
}

/**
 * 上一首。
 *
 * @returns 更新后的快照
 */
export async function prevTrack(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/prev')
}

/**
 * 下一首（只切队列，不启动服务器出声）。
 *
 * @returns 更新后的快照
 */
export async function skipNextTrack(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/skip-next')
}

/**
 * 上一首（只切队列，不启动服务器出声）。
 *
 * @returns 更新后的快照
 */
export async function skipPrevTrack(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/skip-prev')
}

/**
 * 跳转到指定播放位置。
 *
 * @param target 绝对秒（数字）或相对偏移字符串（如 `+5` / `-5s`）
 * @returns 更新后的快照
 */
export async function seekPlayer(
  target: string | number,
): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/seek', {
    target: String(target),
  })
}

/**
 * 设置音量百分比。
 *
 * @param volumePercent 0–100
 * @returns 更新后的快照
 */
export async function setVolume(
  volumePercent: number,
): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/volume', {
    volume_percent: Math.round(Math.min(100, Math.max(0, volumePercent))),
  })
}

/**
 * 静音。
 *
 * @returns 更新后的快照
 */
export async function mutePlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/mute')
}

/**
 * 取消静音。
 *
 * @returns 更新后的快照
 */
export async function unmutePlayer(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/unmute')
}

/**
 * 更新循环/随机模式。
 *
 * @param body 模式字段；未传的字段保持 daemon 现状
 * @returns 更新后的快照
 */
export async function setPlayerMode(body: {
  /** 循环模式：off / one / all */
  repeat_mode?: string | null
  /** 是否随机 */
  shuffle_enabled?: boolean | null
}): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/player/mode', body)
}
