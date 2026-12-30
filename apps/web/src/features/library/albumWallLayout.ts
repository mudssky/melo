import type { AlbumItem } from '../../api/client'

/** 专辑墙展示模式：标准封面墙（默认）/ 纯封面海报墙 / 详情列表 / 带曲目预览的错落瀑布流。 */
export type AlbumWallViewMode = 'grid' | 'poster' | 'list' | 'masonry'

/** 专辑墙排序维度。 */
export type AlbumWallSort = 'recent' | 'title' | 'count' | 'year'

export const ALBUM_WALL_VIEW_STORAGE_KEY = 'melo.albumWall.viewMode'
export const ALBUM_WALL_SORT_STORAGE_KEY = 'melo.albumWall.sort'

/** 模块级复用中文排序器，避免千级专辑排序时重复初始化 ICU Collator 阻塞主线程。 */
const zhCollator = new Intl.Collator('zh-Hans-CN', {
  numeric: true,
  sensitivity: 'base',
})

/**
 * 校验并规范化持久化的专辑墙视图模式，非法值安全回落为默认 `poster`（纯封面海报墙）。
 */
export function parseAlbumWallViewMode(raw: string | null): AlbumWallViewMode {
  if (
    raw === 'grid' ||
    raw === 'poster' ||
    raw === 'list' ||
    raw === 'masonry'
  ) {
    return raw
  }
  return 'poster'
}

/**
 * 校验并规范化持久化的专辑墙排序维度，非法值安全回落为默认 `recent`。
 */
export function parseAlbumWallSort(raw: string | null): AlbumWallSort {
  if (
    raw === 'recent' ||
    raw === 'title' ||
    raw === 'count' ||
    raw === 'year'
  ) {
    return raw
  }
  return 'recent'
}

/**
 * 过滤并排序专辑列表（纯函数，复用缓存 Collator）。
 */
export function filterAndSortAlbums(
  albums: readonly AlbumItem[],
  searchText: string,
  sort: AlbumWallSort,
): AlbumItem[] {
  const keyword = searchText.trim().toLowerCase()
  const filtered = keyword
    ? albums.filter(
        (a) =>
          a.title.toLowerCase().includes(keyword) ||
          (a.artist ?? '').toLowerCase().includes(keyword) ||
          (a.preview_tracks ?? []).some((track) =>
            track.toLowerCase().includes(keyword),
          ),
      )
    : albums

  return [...filtered].sort((a, b) => {
    switch (sort) {
      case 'recent': {
        const cmp = (b.latest_added_at ?? '').localeCompare(
          a.latest_added_at ?? '',
        )
        return cmp !== 0 ? cmp : zhCollator.compare(a.title, b.title)
      }
      case 'count': {
        const cmp = (b.song_count ?? 0) - (a.song_count ?? 0)
        return cmp !== 0 ? cmp : zhCollator.compare(a.title, b.title)
      }
      case 'year': {
        const cmp = (b.year ?? -1) - (a.year ?? -1)
        return cmp !== 0 ? cmp : zhCollator.compare(a.title, b.title)
      }
      case 'title':
        return zhCollator.compare(a.title, b.title)
      default:
        return 0
    }
  })
}

export interface GridMetrics {
  columns: number
  gap: number
  cardWidth: number
  rowHeight: number
}

/**
 * 根据滚动容器实际内容宽度计算各视图的列数、间距与虚拟化行高。
 */
export function computeAlbumGridMetrics(
  contentWidth: number,
  viewMode: AlbumWallViewMode,
): GridMetrics {
  const safeWidth = Math.max(260, contentWidth)

  if (viewMode === 'list') {
    return {
      columns: 1,
      gap: 6,
      cardWidth: safeWidth,
      rowHeight: 62,
    }
  }

  const gap = viewMode === 'poster' ? 10 : viewMode === 'masonry' ? 14 : 16
  const minWidth =
    viewMode === 'poster' ? 148 : viewMode === 'masonry' ? 224 : 172

  const columns = Math.max(1, Math.floor((safeWidth + gap) / (minWidth + gap)))
  const cardWidth = Math.max(
    120,
    Math.floor((safeWidth - gap * (columns - 1)) / columns),
  )

  if (viewMode === 'poster') {
    return {
      columns,
      gap,
      cardWidth,
      rowHeight: cardWidth + gap,
    }
  }

  // 标准封面墙：卡片内边距 (20) + 1:1 封面 (cardWidth - 20) + 封面下间距 (10) + 标题/艺人/年份区 (58) + 行距
  const cardHeight = cardWidth + 68
  return {
    columns,
    gap,
    cardWidth,
    rowHeight: cardHeight + gap,
  }
}

export interface MasonryLayoutItem {
  album: AlbumItem
  index: number
  column: number
  left: number
  top: number
  width: number
  height: number
}

export interface MasonryLayoutResult {
  columns: number
  gap: number
  cardWidth: number
  totalHeight: number
  items: MasonryLayoutItem[]
}

/**
 * 估算单张错落瀑布流卡片高度：由 1:1 封面 + 头部信息 + 实际曲目预览行数决定自然高低差。
 */
export function estimateMasonryCardHeight(
  album: AlbumItem,
  cardWidth: number,
): number {
  const previewCount = Math.min(album.preview_tracks?.length ?? 0, 3)
  const hasMoreTracks =
    (album.song_count ?? 0) > previewCount && previewCount > 0
  // 封面（全宽 1:1）+ 信息区（标题/艺人/年份约 72px）+ 预览区（每行 24px + 上下内边距与更多行）
  const baseHeight = cardWidth + 72
  if (previewCount === 0) {
    return baseHeight
  }
  const previewHeight = 16 + previewCount * 24 + (hasMoreTracks ? 20 : 0)
  return baseHeight + previewHeight
}

/**
 * 最短列贪心算法预计算瀑布流坐标（O(N * cols)，千级专辑耗时 < 1ms，配合可视区裁剪实现全量虚拟滚动）。
 */
export function computeMasonryLayout(
  albums: readonly AlbumItem[],
  contentWidth: number,
): MasonryLayoutResult {
  const { columns, gap, cardWidth } = computeAlbumGridMetrics(
    contentWidth,
    'masonry',
  )
  const colHeights = new Array<number>(columns).fill(0)
  const items: MasonryLayoutItem[] = new Array(albums.length)

  for (let i = 0; i < albums.length; i++) {
    const album = albums[i]
    let targetCol = 0
    for (let c = 1; c < columns; c++) {
      if (colHeights[c] < colHeights[targetCol]) {
        targetCol = c
      }
    }
    const top = colHeights[targetCol]
    const height = estimateMasonryCardHeight(album, cardWidth)
    items[i] = {
      album,
      index: i,
      column: targetCol,
      left: targetCol * (cardWidth + gap),
      top,
      width: cardWidth,
      height,
    }
    colHeights[targetCol] = top + height + gap
  }

  const maxColHeight = colHeights.reduce((max, h) => Math.max(max, h), 0)
  return {
    columns,
    gap,
    cardWidth,
    totalHeight: Math.max(0, maxColHeight - gap),
    items,
  }
}

/**
 * 根据滚动位置与视口高度裁剪出当前可见（含 overscan 缓冲）的瀑布流卡片集合。
 */
export function sliceVisibleMasonryItems(
  items: readonly MasonryLayoutItem[],
  scrollTop: number,
  viewportHeight: number,
  overscanPx = 420,
): MasonryLayoutItem[] {
  const minY = Math.max(0, scrollTop - overscanPx)
  const maxY = scrollTop + Math.max(400, viewportHeight) + overscanPx
  const visible: MasonryLayoutItem[] = []
  for (const item of items) {
    if (item.top + item.height >= minY && item.top <= maxY) {
      visible.push(item)
    }
  }
  return visible
}
