import { apiPost } from './client'
import type { PlayerSnapshot, QueueItem } from './types'

/** 队列批量追加请求体。 */
export type QueueAddRequest = {
  /** 待追加项。 */
  items: QueueItem[]
}

/** 队列单点插入请求体。 */
export type QueueInsertRequest = {
  /** 插入位置（0-based）。 */
  index: number
  /** 待插入项。 */
  item: QueueItem
}

/**
 * 向队列尾部批量追加歌曲。
 *
 * @param items 队列项
 * @returns 最新播放器快照
 */
export async function addQueueItems(
  items: QueueItem[],
): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/add', {
    items,
  } satisfies QueueAddRequest)
}

/**
 * 在指定索引插入一首歌。
 *
 * @param index 插入位置
 * @param item 队列项
 * @returns 最新播放器快照
 */
export async function insertQueueItem(
  index: number,
  item: QueueItem,
): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/insert', {
    index,
    item,
  } satisfies QueueInsertRequest)
}

/**
 * 清空整个播放队列。
 *
 * @returns 最新播放器快照
 */
export async function clearQueue(): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/clear')
}

/**
 * 选择队列索引但不启动服务器出声（浏览器播放模式用）。
 *
 * @param index 队列索引
 * @returns 最新播放器快照
 */
export async function selectQueueIndex(index: number): Promise<PlayerSnapshot> {
  return apiPost<PlayerSnapshot>('/api/queue/select', { index })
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
 * 播放指定队列索引（服务器出声）。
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
