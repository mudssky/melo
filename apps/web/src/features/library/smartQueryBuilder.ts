import type { components } from '../../api/schema'

export type TagSummary = components['schemas']['TagSummary']
export type CustomFieldKeySummary =
  components['schemas']['CustomFieldKeySummary']

/** 标签在条件构造器中的筛选模式：包含或排除。 */
export type TagFilterMode = 'include' | 'exclude'

/** BPM 体感档位标识。 */
export type BpmFeelId = 'slow' | 'mid' | 'upbeat' | 'fast'

/** BPM 体感档位预设描述。 */
export interface BpmFeelPreset {
  id: BpmFeelId
  label: string
  shortLabel: string
  rangeLabel: string
  min: number
  max: number
}

/** 面向大众直观感知的 BPM 节奏体感档位（可随时展开微调精确数值）。 */
export const BPM_FEEL_PRESETS: readonly BpmFeelPreset[] = [
  {
    id: 'slow',
    label: '慢歌舒缓',
    shortLabel: '慢歌',
    rangeLabel: '< 95',
    min: 0,
    max: 94,
  },
  {
    id: 'mid',
    label: '中速轻柔',
    shortLabel: '中速',
    rangeLabel: '95–125',
    min: 95,
    max: 125,
  },
  {
    id: 'upbeat',
    label: '轻快律动',
    shortLabel: '轻快',
    rangeLabel: '126–155',
    min: 126,
    max: 155,
  },
  {
    id: 'fast',
    label: '高燃疾走',
    shortLabel: '高燃',
    rangeLabel: '156+',
    min: 156,
    max: 300,
  },
]

/** 条件积木类型。 */
export type BuilderRule =
  | {
      id: number
      type: 'bpm'
      preset: BpmFeelId | null
      min: number
      max: number
      customRange: boolean
    }
  | { id: number; type: 'rating'; minStars: number }
  | { id: number; type: 'favorite'; value: boolean }
  | { id: number; type: 'lang'; value: string }
  | { id: number; type: 'grouping'; value: string }
  | { id: number; type: 'year'; min: number; max: number }
  | { id: number; type: 'format'; value: string }
  | { id: number; type: 'artist'; value: string }
  | { id: number; type: 'album'; value: string }
  | { id: number; type: 'genre'; value: string }
  | { id: number; type: 'composer'; value: string }
  | { id: number; type: 'lyricist'; value: string }
  | { id: number; type: 'arranger'; value: string }
  | { id: number; type: 'comment'; value: string }
  | { id: number; type: 'dir'; value: string }
  | { id: number; type: 'field'; fieldKey: string; value: string }

/** 可视化条件构造器完整状态。 */
export interface SmartQueryBuilderState {
  /** 标签名 -> `'include' | 'exclude'`。 */
  tagStates: Record<string, TagFilterMode>
  /** 属性与节奏条件积木列表。 */
  rules: BuilderRule[]
  /** 可选自由关键词（无字段前缀）。 */
  freeText: string
}

/** 层级标签分组节点（用于「层级分组树」折叠展示，支撑 200+ 标签）。 */
export interface TagHierarchyGroup {
  groupName: string
  totalSongs: number
  tags: TagSummary[]
}

/** 对含空格的查询值安全加引号。 */
function quoteIfNeeded(raw: string): string {
  const trimmed = raw.trim()
  if (/\s/.test(trimmed)) {
    return `"${trimmed.replace(/"/g, '\\"')}"`
  }
  return trimmed
}

/**
 * 将可视化构造器状态编译为与后端 `SmartQuery` 及 CLI `melo library ls` 100% 互通的查询表达式。
 *
 * # 参数
 * - `state`：构造器状态（已选标签、条件积木与自由关键词）
 *
 * # 返回值
 * - `string`：规范化后的 `SmartQuery` 表达式（空条件返回空字符串）
 */
export function buildSmartQueryDsl(state: SmartQueryBuilderState): string {
  const parts: string[] = []

  for (const [tag, mode] of Object.entries(state.tagStates)) {
    const clean = tag.trim()
    if (!clean) continue
    const token = quoteIfNeeded(clean)
    parts.push(mode === 'include' ? `tag:${token}` : `-tag:${token}`)
  }

  for (const rule of state.rules) {
    switch (rule.type) {
      case 'bpm': {
        const min = Math.max(0, Math.round(rule.min))
        const max = Math.max(0, Math.round(rule.max))
        if (min <= 0 && max > 0 && max < 300) {
          parts.push(`bpm<=${max}`)
        } else if (min > 0 && (max >= 300 || max <= 0)) {
          parts.push(`bpm>=${min}`)
        } else if (min > 0 && max >= min) {
          parts.push(`bpm:${min}..${max}`)
        }
        break
      }
      case 'rating':
        if (rule.minStars > 0) {
          parts.push(`rating>=${rule.minStars}`)
        }
        break
      case 'favorite':
        parts.push(`fav:${rule.value ? 'true' : 'false'}`)
        break
      case 'lang':
        if (rule.value.trim()) {
          parts.push(`lang:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'grouping':
        if (rule.value.trim()) {
          parts.push(`grouping:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'year':
        if (rule.min > 0 && rule.max > 0) {
          parts.push(
            rule.min === rule.max
              ? `year:${rule.min}`
              : `year:${Math.min(rule.min, rule.max)}..${Math.max(rule.min, rule.max)}`,
          )
        }
        break
      case 'format':
        if (rule.value.trim()) {
          parts.push(`format:${rule.value.trim().toLowerCase()}`)
        }
        break
      case 'artist':
        if (rule.value.trim()) {
          parts.push(`artist:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'album':
        if (rule.value.trim()) {
          parts.push(`album:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'genre':
        if (rule.value.trim()) {
          parts.push(`genre:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'composer':
        if (rule.value.trim()) {
          parts.push(`composer:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'lyricist':
        if (rule.value.trim()) {
          parts.push(`lyricist:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'arranger':
        if (rule.value.trim()) {
          parts.push(`arranger:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'comment':
        if (rule.value.trim()) {
          parts.push(`comment:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'dir':
        if (rule.value.trim()) {
          parts.push(`dir:${quoteIfNeeded(rule.value)}`)
        }
        break
      case 'field':
        if (rule.fieldKey.trim() && rule.value.trim()) {
          parts.push(
            `field.${rule.fieldKey.trim().toLowerCase()}:${quoteIfNeeded(rule.value)}`,
          )
        }
        break
    }
  }

  const free = state.freeText.trim()
  if (free) {
    parts.push(free)
  }

  return parts.join(' ')
}

/** 切分支持双引号的查询词项（与后端 `shell_words::split` 语义对齐）。 */
function tokenizeQuery(input: string): string[] {
  const out: string[] = []
  let current = ''
  let inQuotes = false
  let escaped = false
  for (const ch of input) {
    if (escaped) {
      current += ch
      escaped = false
      continue
    }
    if (ch === '\\') {
      escaped = true
      continue
    }
    if (ch === '"') {
      inQuotes = !inQuotes
      continue
    }
    if (!inQuotes && /\s/.test(ch)) {
      if (current) {
        out.push(current)
        current = ''
      }
      continue
    }
    current += ch
  }
  if (current) out.push(current)
  return out
}

/** 根据 `[min, max]` 匹配对应的体感 BPM 档位。 */
export function matchBpmFeelPreset(min: number, max: number): BpmFeelId | null {
  for (const preset of BPM_FEEL_PRESETS) {
    if (preset.min === min && preset.max === max) {
      return preset.id
    }
  }
  return null
}

/**
 * 将已有的 `SmartQuery` 表达式反解析回可视化构造器状态（用于编辑已有智能歌单或承接搜索框内容）。
 *
 * # 参数
 * - `input`：原始 `SmartQuery` 字符串
 *
 * # 返回值
 * - `SmartQueryBuilderState`：结构化构造器状态
 */
export function parseSmartQueryToBuilderState(
  input: string,
): SmartQueryBuilderState {
  const tagStates: Record<string, TagFilterMode> = {}
  const rules: BuilderRule[] = []
  const freeTerms: string[] = []
  let nextId = 1

  for (const token of tokenizeQuery(input)) {
    if (token.startsWith('tag:') && token.length > 4) {
      tagStates[token.slice(4)] = 'include'
    } else if (token.startsWith('-tag:') && token.length > 5) {
      tagStates[token.slice(5)] = 'exclude'
    } else if (token.startsWith('bpm>=')) {
      const min = Number(token.slice(5))
      if (Number.isFinite(min) && min > 0) {
        const preset = matchBpmFeelPreset(min, 300)
        rules.push({
          id: nextId++,
          type: 'bpm',
          preset,
          min,
          max: 300,
          customRange: preset == null,
        })
      }
    } else if (token.startsWith('bpm<=')) {
      const max = Number(token.slice(5))
      if (Number.isFinite(max) && max > 0) {
        const preset = matchBpmFeelPreset(0, max)
        rules.push({
          id: nextId++,
          type: 'bpm',
          preset,
          min: 0,
          max,
          customRange: preset == null,
        })
      }
    } else if (token.startsWith('bpm:')) {
      const raw = token.slice(4)
      const [a, b] = raw.split('..')
      const min = Number(a || 0)
      const max = Number(b || a || 300)
      if (Number.isFinite(min) && Number.isFinite(max)) {
        const preset = matchBpmFeelPreset(min, max)
        rules.push({
          id: nextId++,
          type: 'bpm',
          preset,
          min,
          max,
          customRange: preset == null,
        })
      }
    } else if (token.startsWith('rating>=')) {
      const minStars = Number(token.slice(8))
      if (Number.isFinite(minStars) && minStars > 0) {
        rules.push({ id: nextId++, type: 'rating', minStars })
      }
    } else if (token.startsWith('fav:') || token.startsWith('favorite:')) {
      const val = token.slice(token.indexOf(':') + 1).toLowerCase()
      rules.push({
        id: nextId++,
        type: 'favorite',
        value: val === 'true' || val === '1' || val === 'yes',
      })
    } else if (token.startsWith('lang:') || token.startsWith('language:')) {
      rules.push({
        id: nextId++,
        type: 'lang',
        value: token.slice(token.indexOf(':') + 1),
      })
    } else if (token.startsWith('grouping:')) {
      rules.push({ id: nextId++, type: 'grouping', value: token.slice(9) })
    } else if (token.startsWith('format:')) {
      rules.push({ id: nextId++, type: 'format', value: token.slice(7) })
    } else if (token.startsWith('artist:')) {
      rules.push({ id: nextId++, type: 'artist', value: token.slice(7) })
    } else if (token.startsWith('album:')) {
      rules.push({ id: nextId++, type: 'album', value: token.slice(6) })
    } else if (token.startsWith('genre:')) {
      rules.push({ id: nextId++, type: 'genre', value: token.slice(6) })
    } else if (token.startsWith('composer:')) {
      rules.push({ id: nextId++, type: 'composer', value: token.slice(9) })
    } else if (token.startsWith('lyricist:')) {
      rules.push({ id: nextId++, type: 'lyricist', value: token.slice(9) })
    } else if (token.startsWith('arranger:')) {
      rules.push({ id: nextId++, type: 'arranger', value: token.slice(9) })
    } else if (token.startsWith('comment:')) {
      rules.push({ id: nextId++, type: 'comment', value: token.slice(8) })
    } else if (token.startsWith('dir:') || token.startsWith('path:')) {
      rules.push({
        id: nextId++,
        type: 'dir',
        value: token.slice(token.indexOf(':') + 1),
      })
    } else if (token.startsWith('year:')) {
      const raw = token.slice(5)
      const [a, b] = raw.split('..')
      const min = Number(a)
      const max = Number(b || a)
      if (Number.isFinite(min) && Number.isFinite(max)) {
        rules.push({ id: nextId++, type: 'year', min, max })
      }
    } else if (token.startsWith('field.')) {
      const rest = token.slice(6)
      const colonIdx = rest.indexOf(':')
      if (colonIdx > 0) {
        rules.push({
          id: nextId++,
          type: 'field',
          fieldKey: rest.slice(0, colonIdx).toLowerCase(),
          value: rest.slice(colonIdx + 1),
        })
      } else {
        freeTerms.push(token)
      }
    } else {
      freeTerms.push(token)
    }
  }

  return {
    tagStates,
    rules,
    freeText: freeTerms.join(' '),
  }
}

/**
 * 将标签词典按首个 `/` 前缀聚合成可折叠的层级分组树（无 `/` 的标签归入「常规标签」）。
 *
 * # 参数
 * - `tags`：后端返回的标签词典列表
 *
 * # 返回值
 * - `TagHierarchyGroup[]`：按分组总曲目数倒序排列的层级分组列表
 */
export function groupTagsByHierarchy(tags: TagSummary[]): TagHierarchyGroup[] {
  const map = new Map<string, TagSummary[]>()
  for (const tag of tags) {
    const slashIdx = tag.name.indexOf('/')
    const groupName =
      slashIdx > 0 ? tag.name.slice(0, slashIdx).trim() : '常规标签'
    const list = map.get(groupName) ?? []
    list.push(tag)
    map.set(groupName, list)
  }

  const groups: TagHierarchyGroup[] = []
  for (const [groupName, list] of map.entries()) {
    const sorted = [...list].sort(
      (a, b) => b.song_count - a.song_count || a.name.localeCompare(b.name),
    )
    const totalSongs = sorted.reduce((acc, item) => acc + item.song_count, 0)
    groups.push({ groupName, totalSongs, tags: sorted })
  }

  return groups.sort((a, b) => {
    if (a.groupName === '常规标签' && b.groupName !== '常规标签') return 1
    if (b.groupName === '常规标签' && a.groupName !== '常规标签') return -1
    return b.totalSongs - a.totalSongs || a.groupName.localeCompare(b.groupName)
  })
}

/**
 * 将平均 BPM 数值格式化为带体感标签的易读文案（如 `高燃 (168)`）。
 *
 * # 参数
 * - `avgBpm`：平均 BPM（可能为空）
 *
 * # 返回值
 * - `string`：体感展示文案
 */
export function describeBpmFeel(avgBpm?: number | null): string {
  if (avgBpm == null || avgBpm <= 0) return '--'
  if (avgBpm < 95) return `慢歌 (${avgBpm})`
  if (avgBpm <= 125) return `中速 (${avgBpm})`
  if (avgBpm <= 155) return `轻快 (${avgBpm})`
  return `高燃 (${avgBpm})`
}
