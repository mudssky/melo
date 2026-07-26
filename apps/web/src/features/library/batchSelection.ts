import { fetchSongDetail } from '@/api/library'
import type { QueueItem } from '@/api/types'

/** 单次批量入队/入歌单上限，避免 N+1 详情打爆 daemon。 */
export const BATCH_SONG_LIMIT = 100

/** 详情拉取并发上限。 */
export const BATCH_DETAIL_CONCURRENCY = 5

/**
 * 切换选择集中的 id。
 *
 * @param selected 当前选择
 * @param songId 目标 id
 * @returns 新 Set
 */
export function toggleSongSelection(
  selected: ReadonlySet<number>,
  songId: number,
): Set<number> {
  const next = new Set(selected)
  if (next.has(songId)) {
    next.delete(songId)
  } else {
    next.add(songId)
  }
  return next
}

/**
 * 全选给定 id 列表（替换选择集）。
 *
 * @param songIds 当前页 id
 * @returns 新 Set
 */
export function selectAllSongIds(songIds: readonly number[]): Set<number> {
  return new Set(songIds)
}

/**
 * 截断到批量上限。
 *
 * @param songIds 原始 id
 * @param limit 上限
 * @returns 截断后的 id 列表与是否被截断
 */
export function clampBatchSongIds(
  songIds: readonly number[],
  limit: number = BATCH_SONG_LIMIT,
): { ids: number[]; truncated: boolean } {
  if (songIds.length <= limit) {
    return { ids: [...songIds], truncated: false }
  }
  return { ids: songIds.slice(0, limit), truncated: true }
}

/**
 * 并发池映射：限制同时 in-flight 数量。
 *
 * @param items 输入
 * @param concurrency 并发
 * @param mapper 异步映射
 * @returns 结果数组（与输入同序）
 */
export async function mapPool<T, R>(
  items: readonly T[],
  concurrency: number,
  mapper: (item: T, index: number) => Promise<R>,
): Promise<R[]> {
  const results = new Array<R>(items.length)
  let nextIndex = 0

  /**
   * 单个 worker 循环领取下标。
   *
   * @returns 无
   */
  async function worker(): Promise<void> {
    while (nextIndex < items.length) {
      const current = nextIndex
      nextIndex += 1
      results[current] = await mapper(items[current] as T, current)
    }
  }

  const poolSize = Math.max(1, Math.min(concurrency, items.length || 1))
  await Promise.all(Array.from({ length: poolSize }, () => worker()))
  return results
}

/**
 * 为批量入队组装 QueueItem：缺 path 时拉取详情。
 *
 * @param songIds 歌曲 id
 * @param titleById 可选标题缓存（列表摘要）
 * @returns 成功 items 与失败 id+错误
 */
export async function buildQueueItemsForSongs(
  songIds: readonly number[],
  titleById: ReadonlyMap<number, string> = new Map(),
): Promise<{
  items: QueueItem[]
  failures: Array<{ songId: number; message: string }>
}> {
  const { ids } = clampBatchSongIds(songIds)
  const failures: Array<{ songId: number; message: string }> = []
  const items: QueueItem[] = []

  const settled = await mapPool(
    ids,
    BATCH_DETAIL_CONCURRENCY,
    async (songId) => {
      try {
        const detail = await fetchSongDetail(songId)
        const item: QueueItem = {
          song_id: songId,
          path: detail.path,
          title: titleById.get(songId) ?? detail.title,
          duration_seconds: detail.duration_seconds ?? null,
        }
        return { ok: true as const, item }
      } catch (error) {
        const message =
          error instanceof Error ? error.message : 'fetchSongDetail failed'
        return { ok: false as const, songId, message }
      }
    },
  )

  for (const result of settled) {
    if (result.ok) {
      items.push(result.item)
    } else {
      failures.push({ songId: result.songId, message: result.message })
    }
  }

  return { items, failures }
}

/**
 * 格式化批量操作结果摘要。
 *
 * @param successCount 成功数
 * @param failureCount 失败数
 * @param firstError 首条错误
 * @param truncated 是否触达上限截断
 * @returns 文案
 */
export function formatBatchResultMessage(
  successCount: number,
  failureCount: number,
  firstError?: string,
  truncated = false,
): string {
  const parts: string[] = []
  if (truncated) {
    parts.push(`已截断至 ${BATCH_SONG_LIMIT} 首`)
  }
  if (failureCount === 0) {
    parts.push(`成功 ${successCount} 首`)
  } else {
    parts.push(`成功 ${successCount} · 失败 ${failureCount}`)
    if (firstError) {
      parts.push(firstError)
    }
  }
  return parts.join(' · ')
}
