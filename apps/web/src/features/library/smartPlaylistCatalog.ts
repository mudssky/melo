import type { components } from '../../api/schema'
import type { BuilderRule, CustomFieldKeySummary } from './smartQueryBuilder'

export type EnrichedSongItem = components['schemas']['EnrichedSongItem']
export type EnrichedSongQueryResponse =
  components['schemas']['EnrichedSongQueryResponse']
export type TrackSortBy = components['schemas']['TrackSortBy']
export type SortOrder = components['schemas']['SortOrder']

/** 条件菜单中的单项筛选字段描述。 */
export interface ConditionCatalogEntry {
  cat: '听感与评价' | '标准音乐属性' | '自定义字段（自动发现）'
  type: BuilderRule['type']
  fieldKey?: string
  label: string
  hint: string
  suggestions?: string[]
}

/** 预览列表排序选项。 */
export interface SortOption {
  id: string
  label: string
  sortBy: TrackSortBy
  sortOrder: SortOrder
}

/** 内置静态筛选条件目录（不含动态自动发现的自定义字段）。 */
export const STATIC_CONDITION_CATALOG: readonly ConditionCatalogEntry[] = [
  {
    cat: '听感与评价',
    type: 'bpm',
    label: 'BPM 节奏体感',
    hint: '慢歌 / 中速 / 高燃',
  },
  {
    cat: '听感与评价',
    type: 'rating',
    label: '最低星级评分',
    hint: 'rating>=4.0',
  },
  {
    cat: '听感与评价',
    type: 'favorite',
    label: '红心收藏状态',
    hint: 'fav:true',
  },
  {
    cat: '标准音乐属性',
    type: 'lang',
    label: '歌词 / 音频语言',
    hint: 'lang:jp',
  },
  {
    cat: '标准音乐属性',
    type: 'grouping',
    label: '主分类 Grouping',
    hint: 'grouping:Vtuber',
  },
  {
    cat: '标准音乐属性',
    type: 'year',
    label: '发行年份区间',
    hint: 'year:2018..2025',
  },
  {
    cat: '标准音乐属性',
    type: 'format',
    label: '音频格式',
    hint: 'format:flac',
  },
  {
    cat: '标准音乐属性',
    type: 'artist',
    label: '艺人名',
    hint: 'artist:AZKi',
  },
  {
    cat: '标准音乐属性',
    type: 'album',
    label: '专辑名',
    hint: 'album:叶惠美',
  },
  {
    cat: '标准音乐属性',
    type: 'genre',
    label: '音乐流派',
    hint: 'genre:Electronic',
  },
  {
    cat: '标准音乐属性',
    type: 'composer',
    label: '作曲',
    hint: 'composer:baker',
  },
  {
    cat: '标准音乐属性',
    type: 'lyricist',
    label: '作词',
    hint: 'lyricist:…',
  },
  {
    cat: '标准音乐属性',
    type: 'arranger',
    label: '编曲',
    hint: 'arranger:…',
  },
  {
    cat: '标准音乐属性',
    type: 'comment',
    label: '备注 / 出处',
    hint: 'comment:主题曲',
  },
  {
    cat: '标准音乐属性',
    type: 'dir',
    label: '所在物理目录',
    hint: 'dir:AnimeSongs',
  },
]

/** 条件类型到中文标题的映射表。 */
export const RULE_TYPE_LABELS: Readonly<Record<string, string>> =
  Object.fromEntries(
    STATIC_CONDITION_CATALOG.map((item) => [item.type, item.label]),
  )

/** 右栏预览列表支持的排序方式。 */
export const SORT_OPTIONS: readonly SortOption[] = [
  {
    id: 'default',
    label: '排序：默认相关',
    sortBy: 'default',
    sortOrder: 'asc',
  },
  {
    id: 'rating',
    label: '排序：评分从高到低',
    sortBy: 'rating',
    sortOrder: 'desc',
  },
  {
    id: 'bpm_desc',
    label: '排序：BPM 从快到慢',
    sortBy: 'bpm',
    sortOrder: 'desc',
  },
  {
    id: 'bpm_asc',
    label: '排序：BPM 从慢到快',
    sortBy: 'bpm',
    sortOrder: 'asc',
  },
  {
    id: 'added_desc',
    label: '排序：最近入库',
    sortBy: 'added_at',
    sortOrder: 'desc',
  },
]

/**
 * 将后端查询返回的富元数据曲目转换为播放器队列可播放条目。
 *
 * # 参数
 * - `song`：后端返回的 `EnrichedSongItem`
 *
 * # 返回值
 * - 适配 `usePlayerStore.playFromList` 的曲目对象
 */
export function enrichedToPlayable(song: EnrichedSongItem) {
  return {
    id: song.id,
    title: song.title,
    artist: song.artist || '未知艺人',
    duration_seconds: song.duration_seconds ?? null,
    lyrics_source_kind: song.lyrics_source_kind,
    is_favorite: song.is_favorite,
    rating: song.rating,
  }
}

/**
 * 将秒数汇总格式化为 `Xh Ym` 或 `Ym` 形式，用于命中统计卡片。
 *
 * # 参数
 * - `seconds`：总时长（秒）
 *
 * # 返回值
 * - `string`：面向用户的时长文本
 */
export function formatTotalMinutes(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '0m'
  const totalMin = Math.floor(seconds / 60)
  const hrs = Math.floor(totalMin / 60)
  const mins = totalMin % 60
  return hrs > 0 ? `${hrs}h ${mins}m` : `${mins}m`
}

/**
 * 将静态条件目录与自动发现的自定义字段合并为完整条件菜单列表。
 *
 * # 参数
 * - `customFieldKeys`：曲库自动发现的自定义字段摘要列表
 *
 * # 返回值
 * - `ConditionCatalogEntry[]`：合并后的条件菜单条目
 */
export function buildConditionCatalog(
  customFieldKeys: readonly CustomFieldKeySummary[],
): ConditionCatalogEntry[] {
  const dynamic: ConditionCatalogEntry[] = customFieldKeys.map((cf) => ({
    cat: '自定义字段（自动发现）',
    type: 'field',
    fieldKey: cf.key,
    label: `${cf.key}（${cf.song_count} 首）`,
    hint: `field.${cf.key}`,
    suggestions: cf.top_values,
  }))
  return [...STATIC_CONDITION_CATALOG, ...dynamic]
}

/**
 * 按搜索词过滤条件目录并按分类名称分组。
 *
 * # 参数
 * - `catalog`：完整条件目录
 * - `search`：用户输入的关键字
 *
 * # 返回值
 * - `[string, ConditionCatalogEntry[]][]`：按出现顺序排列的 `[分类名, 条件条目列表]`
 */
export function filterConditionCatalogGroups(
  catalog: readonly ConditionCatalogEntry[],
  search: string,
): [string, ConditionCatalogEntry[]][] {
  const q = search.trim().toLowerCase()
  const grouped = new Map<string, ConditionCatalogEntry[]>()
  for (const item of catalog) {
    if (
      q &&
      !item.label.toLowerCase().includes(q) &&
      !item.hint.toLowerCase().includes(q) &&
      !item.cat.toLowerCase().includes(q)
    ) {
      continue
    }
    const list = grouped.get(item.cat) ?? []
    list.push(item)
    grouped.set(item.cat, list)
  }
  return Array.from(grouped.entries())
}

/**
 * 根据所选条件目录条目创建带默认值的 `BuilderRule`。
 *
 * # 参数
 * - `entry`：选中的条件目录项
 * - `id`：新规则的唯一序号
 *
 * # 返回值
 * - `BuilderRule`：初始化后的条件积木
 */
export function createRuleFromCatalogEntry(
  entry: ConditionCatalogEntry,
  id: number,
): BuilderRule {
  switch (entry.type) {
    case 'bpm':
      return {
        id,
        type: 'bpm',
        preset: 'upbeat',
        min: 126,
        max: 155,
        customRange: false,
      }
    case 'rating':
      return { id, type: 'rating', minStars: 4 }
    case 'favorite':
      return { id, type: 'favorite', value: true }
    case 'lang':
      return { id, type: 'lang', value: 'jp' }
    case 'year':
      return { id, type: 'year', min: 2018, max: 2026 }
    case 'format':
      return { id, type: 'format', value: 'flac' }
    case 'field':
      return {
        id,
        type: 'field',
        fieldKey: entry.fieldKey ?? 'vtubername',
        value: entry.suggestions?.[0] ?? '',
      }
    default:
      return { id, type: entry.type, value: '' }
  }
}
