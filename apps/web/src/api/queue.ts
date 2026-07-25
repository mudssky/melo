import { apiPost } from './client'
import type { PlayerSnapshot } from './types'

/**
 * 清空整个播放队列。
 *
 * @returns 最新播放器快照
 */
export async function clearQueue(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/clear')
}

/**
 * 删除指定索引的队列项。
 *
 * @param index 队列索引（0-based）
 * @returns 最新播放器快照
 */
export async function removeQueueItem(index: number): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/remove', { index })
}

/**
 * 移动队列项。
 *
 * @param from 源索引
 * @param to 目标索引
 * @returns 最新播放器快照
 */
export async function moveQueueItem(
  from: number,
  to: number,
): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/move', { from, to })
}

/**
 * 播放指定队列索引。
 *
 * @param index 队列索引
 * @returns 最新播放器快照
 */
export async function playQueueIndex(index: number): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/play', { index })
}

/**
 * 计算上移后的目标索引。
 *
 * @param index 当前索引
 * @returns 目标索引；已在顶部时返回 null
 */
export function previousQueueIndex(index: number): number | null {
  if (index <= 0) {
    return null
  }
  return index - 1
}

/**
 * 计算下移后的目标索引。
 *
 * @param index 当前索引
 * @param length 队列长度
 * @returns 目标索引；已在底部时返回 null
 */
export function nextQueueIndex(index: number, length: number): number | null {
  if (index < 0 || index >= length - 1) {
    return null
  }
  return index + 1
}
