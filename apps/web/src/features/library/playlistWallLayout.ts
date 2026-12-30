import type { UnifiedPlaylistCard } from './AlbumsAndPlaylistsView'

/** 歌单总览墙展示模式：封面大卡片墙（默认）/ 紧凑详情列表。 */
export type PlaylistWallViewMode = 'grid' | 'list'

/** 歌单总览墙排序维度。 */
export type PlaylistWallSort = 'recent' | 'count' | 'name'

/** 排序方向。 */
export type PlaylistWallSortOrder = 'asc' | 'desc'

/** 歌单类型筛选。 */
export type PlaylistWallFilter = 'all' | 'custom' | 'folder'

export const PLAYLIST_WALL_VIEW_STORAGE_KEY = 'melo.playlistWall.viewMode'
export const PLAYLIST_WALL_SORT_STORAGE_KEY = 'melo.playlistWall.sort'
export const PLAYLIST_WALL_ORDER_STORAGE_KEY = 'melo.playlistWall.sortOrder'

/** 模块级复用中文排序器，避免大列表排序时重复构造 ICU Collator。 */
const zhCollator = new Intl.Collator('zh-Hans-CN', {
  numeric: true,
  sensitivity: 'base',
})

/**
 * 校验并规范化持久化的歌单总览视图模式，非法值回落默认 `'grid'`（封面大卡片墙）。
 *
 * # 参数
 * - `raw`：localStorage 原始字符串
 *
 * # 返回值
 * - `PlaylistWallViewMode`
 */
export function parsePlaylistWallViewMode(
  raw: string | null,
): PlaylistWallViewMode {
  if (raw === 'grid' || raw === 'list') return raw
  return 'grid'
}

/**
 * 校验并规范化持久化的歌单排序维度，非法值回落默认 `'recent'`（最近更新）。
 *
 * # 参数
 * - `raw`：localStorage 原始字符串
 *
 * # 返回值
 * - `PlaylistWallSort`
 */
export function parsePlaylistWallSort(raw: string | null): PlaylistWallSort {
  if (raw === 'recent' || raw === 'count' || raw === 'name') return raw
  return 'recent'
}

/**
 * 校验并规范化排序方向；缺省根据维度返回自然默认方向（名称升序，其余降序）。
 *
 * # 参数
 * - `raw`：localStorage 原始字符串
 * - `sort`：当前排序维度
 *
 * # 返回值
 * - `PlaylistWallSortOrder`
 */
export function parsePlaylistWallSortOrder(
  raw: string | null,
  sort: PlaylistWallSort,
): PlaylistWallSortOrder {
  if (raw === 'asc' || raw === 'desc') return raw
  return sort === 'name' ? 'asc' : 'desc'
}

/**
 * 返回每个排序维度的自然默认方向。
 *
 * # 参数
 * - `sort`：排序维度
 *
 * # 返回值
 * - `PlaylistWallSortOrder`
 */
export function defaultOrderForPlaylistSort(
  sort: PlaylistWallSort,
): PlaylistWallSortOrder {
  return sort === 'name' ? 'asc' : 'desc'
}

/**
 * 筛选并排序歌单列表（纯函数，支持类型过滤、关键词检索与升降序排序）。
 *
 * # 参数
 * - `cards`：统一合并后的歌单条目列表
 * - `filter`：类型筛选（`all` / `custom` / `folder`）
 * - `searchText`：搜索关键字
 * - `sort`：排序维度（`recent` / `count` / `name`）
 * - `order`：排序方向（`asc` / `desc`）
 *
 * # 返回值
 * - `UnifiedPlaylistCard[]`：过滤并排好序的新数组
 */
export function filterAndSortPlaylists(
  cards: readonly UnifiedPlaylistCard[],
  filter: PlaylistWallFilter,
  searchText: string,
  sort: PlaylistWallSort,
  order: PlaylistWallSortOrder = defaultOrderForPlaylistSort(sort),
): UnifiedPlaylistCard[] {
  const byType =
    filter === 'all'
      ? cards
      : filter === 'folder'
        ? cards.filter((c) => c.kind === 'folder')
        : cards.filter((c) => c.kind !== 'folder')

  const keyword = searchText.trim().toLowerCase()
  const filtered = keyword
    ? byType.filter(
        (c) =>
          c.name.toLowerCase().includes(keyword) ||
          c.subtitle.toLowerCase().includes(keyword) ||
          (c.stored?.description ?? '').toLowerCase().includes(keyword),
      )
    : byType

  const factor = order === 'asc' ? 1 : -1

  return [...filtered].sort((a, b) => {
    let cmp = 0
    switch (sort) {
      case 'recent': {
        const ta = a.updatedAt ?? ''
        const tb = b.updatedAt ?? ''
        if (ta !== tb) {
          // 空时间始终沉底，避免空白项在升序时排在最前面
          if (!ta) return 1
          if (!tb) return -1
          cmp = ta.localeCompare(tb) * factor
        }
        break
      }
      case 'count':
        cmp = (a.count - b.count) * factor
        break
      case 'name':
        cmp = zhCollator.compare(a.name, b.name) * factor
        break
    }
    if (cmp !== 0) return cmp
    return zhCollator.compare(a.name, b.name)
  })
}

export interface PlaylistGridMetrics {
  columns: number
  gap: number
  cardWidth: number
  rowHeight: number
}

/**
 * 根据滚动容器内容宽度计算歌单总览墙各视图的列数、间距与虚拟化行高。
 *
 * # 参数
 * - `contentWidth`：滚动区域内容宽度（px）
 * - `viewMode`：当前视图模式
 *
 * # 返回值
 * - `PlaylistGridMetrics`
 */
export function computePlaylistGridMetrics(
  contentWidth: number,
  viewMode: PlaylistWallViewMode,
): PlaylistGridMetrics {
  const safeWidth = Math.max(260, contentWidth)

  if (viewMode === 'list') {
    return {
      columns: 1,
      gap: 6,
      cardWidth: safeWidth,
      rowHeight: 64,
    }
  }

  const gap = 16
  const minWidth = 178
  const columns = Math.max(1, Math.floor((safeWidth + gap) / (minWidth + gap)))
  const cardWidth = Math.max(
    140,
    Math.floor((safeWidth - gap * (columns - 1)) / columns),
  )
  // 卡片内边距 (20) + 1:1 封面 (cardWidth - 20) + 封面下间距 (10) + 标题与统计行 (50) + 行距 (16)
  const cardHeight = cardWidth + 62
  return {
    columns,
    gap,
    cardWidth,
    rowHeight: cardHeight + gap,
  }
}

/**
 * 将歌单累计秒数格式化为简洁中文时长（如 `1 小时 18 分`、`42 分钟`、`3 分 20 秒`）。
 *
 * # 参数
 * - `seconds`：累计总时长（秒）
 *
 * # 返回值
 * - `string`：面向用户的时长文案
 */
export function formatTotalDuration(seconds?: number | null): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) {
    return '0 分钟'
  }
  const totalSecs = Math.round(seconds)
  const hours = Math.floor(totalSecs / 3600)
  const minutes = Math.floor((totalSecs % 3600) / 60)
  const remSecs = totalSecs % 60

  if (hours > 0) {
    return minutes > 0 ? `${hours} 小时 ${minutes} 分` : `${hours} 小时`
  }
  if (minutes >= 10) {
    return `${minutes} 分钟`
  }
  if (minutes > 0) {
    return remSecs > 0 ? `${minutes} 分 ${remSecs} 秒` : `${minutes} 分钟`
  }
  return `${remSecs} 秒`
}

/**
 * 格式化歌单更新时间戳为简洁日期（`YYYY-MM-DD`）。
 *
 * # 参数
 * - `iso`：RFC3339 时间文本
 *
 * # 返回值
 * - `string`：日期文本，空或非法时返回 `—`
 */
export function formatPlaylistUpdatedDate(iso?: string | null): string {
  if (!iso) return '—'
  const match = iso.match(/^(\d{4}-\d{2}-\d{2})/)
  if (match) return match[1]
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return '—'
  return parsed.toISOString().slice(0, 10)
}
