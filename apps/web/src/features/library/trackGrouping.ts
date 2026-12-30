import type { components } from '../../api/schema'
import type { TrackTableRow } from './TrackTable'

/** 曲目列表分组维度：平铺（默认）/ 按专辑 / 按艺人。 */
export type TrackGroupMode = 'flat' | 'album' | 'artist'

/** 艺人墙视图模式：圆形头像卡片墙（默认）/ 紧凑列表。 */
export type ArtistWallViewMode = 'grid' | 'list'

/** 艺人墙排序维度。 */
export type ArtistWallSort = 'songs' | 'albums' | 'recent' | 'name'

export type ArtistItem = components['schemas']['LibraryArtistItem']

export const ARTIST_WALL_VIEW_STORAGE_KEY = 'melo.artistWall.viewMode'
export const ARTIST_WALL_SORT_STORAGE_KEY = 'melo.artistWall.sort'

const GROUP_MODE_STORAGE_PREFIX = 'melo.trackGroupMode.'
const UNKNOWN_ALBUM_KEY = '__unknown_album__'
const UNKNOWN_ARTIST_KEY = '__unknown_artist__'

const zhCollator = new Intl.Collator('zh-Hans-CN', {
  numeric: true,
  sensitivity: 'base',
})

/** 单个曲目分组的元数据摘要。 */
export interface TrackGroupMeta {
  /** 稳定分组键。 */
  key: string
  /** 展示名（空值回落「未知专辑」或「未知艺人」）。 */
  label: string
  /** 是否属于未归属兜底组（排序时始终沉底）。 */
  isUnknown: boolean
  /** 分组维度。 */
  kind: 'album' | 'artist'
  /** 分组内曲目数。 */
  count: number
  /** 分组累计时长（秒）。 */
  totalDurationSeconds: number
  /** 代表封面曲目 ID（取组内首曲 ID）。 */
  coverSongId: number
  /** 组内曲目（保持传入曲目列表的当前排序）。 */
  songs: TrackTableRow[]
}

/** 混合虚拟滚动列表的单行模型：分组头行或曲目行。 */
export type VirtualTrackListItem =
  | {
      type: 'header'
      key: string
      group: TrackGroupMeta
      collapsed: boolean
    }
  | {
      type: 'track'
      key: string
      song: TrackTableRow
      /** 在原始 `songs` 数组中的索引。 */
      originalIndex: number
      /** 在当前分组展示顺序（`orderedSongs`）中的全局索引，用于分组模式下全队列起播。 */
      orderedIndex: number
      /** 在所属分组内的 1-based 序号。 */
      indexInGroup: number
      /** 所属分组键。 */
      groupKey: string
    }

/** 分组计算结果。 */
export interface GroupedTracksResult {
  /** 所有排好序的分组元信息（用于计算总分组数、全折叠/全展开）。 */
  groups: TrackGroupMeta[]
  /** 按当前分组展示顺序拼接的全部曲目（点击组内单曲起播时用于装入完整播放队列）。 */
  orderedSongs: TrackTableRow[]
  /** 展平后供 `@tanstack/react-virtual` 直接渲染的混合虚拟行。 */
  virtualItems: VirtualTrackListItem[]
}

/**
 * 校验并解析持久化的曲目分组模式，非法值回落 `'flat'`。
 *
 * # 参数
 * - `raw`：原始字符串
 *
 * # 返回值
 * - `TrackGroupMode`
 */
export function parseTrackGroupMode(raw: string | null): TrackGroupMode {
  if (raw === 'flat' || raw === 'album' || raw === 'artist') return raw
  return 'flat'
}

/**
 * 按视图键读取已持久化的分组模式。
 *
 * # 参数
 * - `viewKey`：视图唯一标识（如 `favorites`、`playlist:ACG`）
 *
 * # 返回值
 * - `TrackGroupMode`
 */
export function loadTrackGroupMode(viewKey: string): TrackGroupMode {
  if (typeof window === 'undefined') return 'flat'
  return parseTrackGroupMode(
    window.localStorage.getItem(`${GROUP_MODE_STORAGE_PREFIX}${viewKey}`),
  )
}

/**
 * 按视图键持久化曲目分组模式。
 *
 * # 参数
 * - `viewKey`：视图唯一标识
 * - `mode`：新的分组模式
 *
 * # 返回值
 * - 无
 */
export function saveTrackGroupMode(viewKey: string, mode: TrackGroupMode) {
  if (typeof window === 'undefined') return
  window.localStorage.setItem(`${GROUP_MODE_STORAGE_PREFIX}${viewKey}`, mode)
}

/**
 * 将已排序的曲目列表在内存中按 `album` 或 `artist` 归组并展平为虚拟滚动混合行：
 * - 分组之间按曲目数降序，同数按中文名称升序，未归属的「未知专辑 / 未知艺人」始终沉底；
 * - 组内曲目完全保留传入 `songs` 的当前排序，与表头/下拉排序实时联动；
 * - 同步返回 `orderedSongs`（按分组展示顺序拼接），供点单曲起播全列表使用。
 *
 * # 参数
 * - `songs`：当前已排好序的曲目数组
 * - `mode`：分组维度（`'flat'` / `'album'` / `'artist'`）
 * - `collapsedKeys`：当前已折叠的分组键集合
 *
 * # 返回值
 * - `GroupedTracksResult`
 */
export function buildGroupedTrackRows(
  songs: readonly TrackTableRow[],
  mode: TrackGroupMode,
  collapsedKeys: ReadonlySet<string>,
): GroupedTracksResult {
  if (mode === 'flat') {
    const orderedSongs = [...songs]
    const virtualItems: VirtualTrackListItem[] = songs.map((song, idx) => ({
      type: 'track',
      key: `track:${song.id}:${idx}`,
      song,
      originalIndex: idx,
      orderedIndex: idx,
      indexInGroup: idx + 1,
      groupKey: 'flat',
    }))
    return { groups: [], orderedSongs, virtualItems }
  }

  interface Bucket {
    key: string
    label: string
    isUnknown: boolean
    totalDurationSeconds: number
    coverSongId: number
    entries: { song: TrackTableRow; originalIndex: number }[]
  }

  const buckets = new Map<string, Bucket>()

  for (let i = 0; i < songs.length; i += 1) {
    const song = songs[i]
    const rawValue =
      mode === 'album' ? (song.album ?? '').trim() : (song.artist ?? '').trim()
    const isUnknown = rawValue.length === 0
    const key = isUnknown
      ? mode === 'album'
        ? UNKNOWN_ALBUM_KEY
        : UNKNOWN_ARTIST_KEY
      : `${mode}:${rawValue.toLowerCase()}`
    const label = isUnknown
      ? mode === 'album'
        ? '未知专辑'
        : '未知艺人'
      : rawValue

    let bucket = buckets.get(key)
    if (!bucket) {
      bucket = {
        key,
        label,
        isUnknown,
        totalDurationSeconds: 0,
        coverSongId: song.id,
        entries: [],
      }
      buckets.set(key, bucket)
    }
    const dur = song.duration_seconds
    if (dur != null && Number.isFinite(dur) && dur > 0) {
      bucket.totalDurationSeconds += dur
    }
    bucket.entries.push({ song, originalIndex: i })
  }

  // 分组排序：未归属沉底；其余按曲目数降序，同数按中文名称升序
  const sortedBuckets = [...buckets.values()].sort((a, b) => {
    if (a.isUnknown !== b.isUnknown) return a.isUnknown ? 1 : -1
    const countDiff = b.entries.length - a.entries.length
    if (countDiff !== 0) return countDiff
    return zhCollator.compare(a.label, b.label)
  })

  const groups: TrackGroupMeta[] = []
  const orderedSongs: TrackTableRow[] = []
  const virtualItems: VirtualTrackListItem[] = []

  for (const bucket of sortedBuckets) {
    const groupSongs = bucket.entries.map((e) => e.song)
    const groupMeta: TrackGroupMeta = {
      key: bucket.key,
      label: bucket.label,
      isUnknown: bucket.isUnknown,
      kind: mode,
      count: groupSongs.length,
      totalDurationSeconds: bucket.totalDurationSeconds,
      coverSongId: bucket.coverSongId,
      songs: groupSongs,
    }
    groups.push(groupMeta)

    const collapsed = collapsedKeys.has(bucket.key)
    virtualItems.push({
      type: 'header',
      key: `header:${bucket.key}`,
      group: groupMeta,
      collapsed,
    })

    for (let j = 0; j < bucket.entries.length; j += 1) {
      const { song, originalIndex } = bucket.entries[j]
      const orderedIndex = orderedSongs.length
      orderedSongs.push(song)
      if (!collapsed) {
        virtualItems.push({
          type: 'track',
          key: `track:${bucket.key}:${song.id}:${originalIndex}`,
          song,
          originalIndex,
          orderedIndex,
          indexInGroup: j + 1,
          groupKey: bucket.key,
        })
      }
    }
  }

  return { groups, orderedSongs, virtualItems }
}

/** 校验并解析持久化的艺人墙视图模式（默认 `'grid'` 圆形头像卡片墙）。 */
export function parseArtistWallViewMode(
  raw: string | null,
): ArtistWallViewMode {
  if (raw === 'grid' || raw === 'list') return raw
  return 'grid'
}

/** 校验并解析持久化的艺人墙排序维度（默认 `'songs'` 曲目最多）。 */
export function parseArtistWallSort(raw: string | null): ArtistWallSort {
  if (
    raw === 'songs' ||
    raw === 'albums' ||
    raw === 'recent' ||
    raw === 'name'
  ) {
    return raw
  }
  return 'songs'
}

/**
 * 过滤并排序艺人列表（纯函数）。
 *
 * # 参数
 * - `artists`：后端返回的艺人聚合列表
 * - `searchText`：搜索关键字
 * - `sort`：排序维度（`songs` / `albums` / `recent` / `name`）
 *
 * # 返回值
 * - `ArtistItem[]`：过滤并排好序的艺人数组
 */
export function filterAndSortArtists(
  artists: readonly ArtistItem[],
  searchText: string,
  sort: ArtistWallSort,
): ArtistItem[] {
  const keyword = searchText.trim().toLowerCase()
  const filtered = keyword
    ? artists.filter((a) => a.name.toLowerCase().includes(keyword))
    : artists

  return [...filtered].sort((a, b) => {
    switch (sort) {
      case 'songs': {
        const cmp = (b.song_count ?? 0) - (a.song_count ?? 0)
        return cmp !== 0 ? cmp : zhCollator.compare(a.name, b.name)
      }
      case 'albums': {
        const cmp = (b.album_count ?? 0) - (a.album_count ?? 0)
        if (cmp !== 0) return cmp
        const songCmp = (b.song_count ?? 0) - (a.song_count ?? 0)
        return songCmp !== 0 ? songCmp : zhCollator.compare(a.name, b.name)
      }
      case 'recent': {
        const cmp = (b.latest_added_at ?? '').localeCompare(
          a.latest_added_at ?? '',
        )
        return cmp !== 0 ? cmp : zhCollator.compare(a.name, b.name)
      }
      default:
        return zhCollator.compare(a.name, b.name)
    }
  })
}

export interface ArtistGridMetrics {
  columns: number
  gap: number
  cardWidth: number
  rowHeight: number
}

/**
 * 根据滚动容器内容宽度计算艺人视图的网格列数与虚拟化行高。
 *
 * # 参数
 * - `contentWidth`：滚动区域内容宽度（px）
 * - `viewMode`：视图模式（`grid` / `list`）
 *
 * # 返回值
 * - `ArtistGridMetrics`
 */
export function computeArtistGridMetrics(
  contentWidth: number,
  viewMode: ArtistWallViewMode,
): ArtistGridMetrics {
  const safeWidth = Math.max(260, contentWidth)
  if (viewMode === 'list') {
    return {
      columns: 1,
      gap: 6,
      cardWidth: safeWidth,
      rowHeight: 60,
    }
  }
  const gap = 16
  const minWidth = 164
  const columns = Math.max(1, Math.floor((safeWidth + gap) / (minWidth + gap)))
  const cardWidth = Math.max(
    132,
    Math.floor((safeWidth - gap * (columns - 1)) / columns),
  )
  // 圆形头像 (cardWidth - 28) + 上下留白与名称/曲目统计 (78) + 行距 (16)
  const cardHeight = cardWidth + 54
  return {
    columns,
    gap,
    cardWidth,
    rowHeight: cardHeight + gap,
  }
}
