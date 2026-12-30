import type { components } from '../../api/schema.d.ts'

export type RecognizeMatchItem = components['schemas']['RecognizeMatchItem']
export type LandmarkCoverageSummary =
  components['schemas']['LandmarkCoverageSummary']

/** 实时麦克风识曲前端渐进试探时间点（秒），与后端保持一致。 */
export const BROWSER_LIVE_PROBE_SECONDS = [4, 8, 12] as const

/** 浏览器实时识曲最大录制时长（秒）。 */
export const BROWSER_LIVE_MAX_SECONDS = 15

/** 结构化 SmartQuery 字段前缀匹配模式（用于区分普通关键词与条件表达式）。 */
const STRUCTURED_TOKEN_RE =
  /^(?:-?tags?:|artist:|album:|genre:|year:|fav:|favorite:|rating(?:>=|<=|:)|bpm(?:>=|<=|:)|lang:|language:|grouping:|format:|dir:|path:|composer:|lyricist:|arranger:|comment:|lyrics:|lrc:|field\.)/i

/**
 * 结合「仅搜歌词」开关构造实际提交给 `/api/library/search` 的 SmartQuery 字符串。
 *
 * - 关闭时原样返回用户输入；
 * - 开启时保留已有结构化过滤条件（如 `artist:周杰伦`、`tag:怀旧`），将其余普通关键词自动包装为 `lyrics:...`，
 *   实现「歌词关键词 + 艺人/标签/年代」的无缝组合检索。
 *
 * # 参数
 * - `rawQuery`：搜索框原始文本
 * - `lyricsSearchMode`：是否开启「搜歌词」模式
 *
 * # 返回值
 * - `string`：最终发送给后端的查询表达式
 */
export function buildEffectiveSearchQuery(
  rawQuery: string,
  lyricsSearchMode: boolean,
): string {
  const trimmed = rawQuery.trim()
  if (!trimmed || !lyricsSearchMode) {
    return trimmed
  }

  // 尊重引号短语拆分，保留带前缀的条件 token，只对裸关键词加 lyrics:
  const tokens = trimmed.match(/"[^"]*"|'[^']*'|\S+/g) ?? [trimmed]
  const out: string[] = []
  for (const token of tokens) {
    if (STRUCTURED_TOKEN_RE.test(token)) {
      out.push(token)
      continue
    }
    const stripped =
      (token.startsWith('"') && token.endsWith('"')) ||
      (token.startsWith("'") && token.endsWith("'"))
        ? token.slice(1, -1).trim()
        : token
    if (!stripped) continue
    if (/\s/.test(stripped)) {
      const escaped = stripped.replaceAll('"', '\\"')
      out.push(`lyrics:"${escaped}"`)
    } else {
      out.push(`lyrics:${stripped}`)
    }
  }
  return out.join(' ')
}

/** 高亮分段结构（避免拼接危险 HTML，纯 React 节点安全渲染）。 */
export interface HighlightSegment {
  offset: number
  text: string
  highlight: boolean
}

/**
 * 按大小写不敏感将命中歌词句段拆分为普通文本与高亮词片段。
 *
 * # 参数
 * - `lineText`：命中歌词句文本
 * - `matchedTerm`：命中的关键词
 *
 * # 返回值
 * - `HighlightSegment[]`：分段列表
 */
export function splitHighlightedSnippet(
  lineText: string,
  matchedTerm: string,
): HighlightSegment[] {
  const term = matchedTerm.trim()
  if (!lineText || !term) {
    return lineText ? [{ offset: 0, text: lineText, highlight: false }] : []
  }

  const lowerLine = lineText.toLowerCase()
  const lowerTerm = term.toLowerCase()
  const segments: HighlightSegment[] = []
  let cursor = 0

  while (cursor < lineText.length) {
    const idx = lowerLine.indexOf(lowerTerm, cursor)
    if (idx === -1) {
      segments.push({
        offset: cursor,
        text: lineText.slice(cursor),
        highlight: false,
      })
      break
    }
    if (idx > cursor) {
      segments.push({
        offset: cursor,
        text: lineText.slice(cursor, idx),
        highlight: false,
      })
    }
    segments.push({
      offset: idx,
      text: lineText.slice(idx, idx + term.length),
      highlight: true,
    })
    cursor = idx + term.length
  }

  return segments
}

/**
 * 判断识曲结果是否已达到早停高置信度门槛（与后端 `EARLY_STOP_MIN_CONFIDENCE` 对齐）。
 *
 * # 参数
 * - `matches`：识曲候选列表
 *
 * # 返回值
 * - `boolean`：达到早停门槛时为 `true`
 */
export function isHighConfidenceRecognizeMatch(
  matches: readonly RecognizeMatchItem[],
): boolean {
  const top = matches[0]
  if (!top) return false
  return top.confidence >= 0.35 && top.aligned_votes >= 12
}

/**
 * 格式化 Landmark 本地索引字节体积为易读字符串。
 *
 * # 参数
 * - `bytes`：字节数
 *
 * # 返回值
 * - `string`：如 `0 B`、`248 KB`、`36.4 MB`
 */
export function formatRecognizeIndexBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes < 1024) return `${Math.round(bytes)} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

/**
 * 计算 Landmark 索引覆盖百分比（`0..=100`）。
 *
 * # 参数
 * - `coverage`：覆盖率统计对象
 *
 * # 返回值
 * - `number`：整数百分比
 */
export function computeLandmarkCoveragePercent(
  coverage?: LandmarkCoverageSummary | null,
): number {
  if (!coverage || coverage.total_songs <= 0) return 0
  return Math.min(
    100,
    Math.round((coverage.indexed_songs / coverage.total_songs) * 100),
  )
}
