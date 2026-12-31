import type {
  PluginLyricsCandidate,
  PluginSummary,
  ScrapeMetadataItem,
} from '../../api/client'

const PRELOAD_COUNT_STORAGE_KEY = 'melo.scrape.preloadCount'

export const SCRAPE_PRELOAD_OPTIONS = [
  { value: 0, label: '不预加载' },
  { value: 3, label: '预加载前 3 条' },
  { value: 5, label: '预加载前 5 条' },
] as const

export type ScrapeSortMode = 'match_then_priority' | 'priority_first'

/** 读取本地持久化的刮削详情预加载条数（默认 3）。 */
export function loadScrapePreloadCount(): number {
  try {
    const raw = window.localStorage.getItem(PRELOAD_COUNT_STORAGE_KEY)
    if (raw == null) return 3
    const num = Number(raw)
    if (num === 0 || num === 3 || num === 5) return num
  } catch {
    // 忽略受限环境下的 localStorage 访问异常
  }
  return 3
}

/** 持久化刮削详情预加载条数。 */
export function saveScrapePreloadCount(count: number): void {
  try {
    window.localStorage.setItem(PRELOAD_COUNT_STORAGE_KEY, String(count))
  } catch {
    // 忽略受限环境下的写入异常
  }
}

/** 按后端一致规则排序插件（priority 升序，同优先级按 id 字典序）。 */
export function sortPluginsByPriority(
  plugins: readonly PluginSummary[],
): PluginSummary[] {
  return [...plugins].sort((a, b) => {
    const pa = a.priority ?? 100
    const pb = b.priority ?? 100
    if (pa !== pb) return pa - pb
    return a.id.localeCompare(b.id)
  })
}

/** 构造插件 ID → 1-based 顺位映射。 */
export function buildPluginRankMap(
  orderedPlugins: readonly PluginSummary[],
): Map<string, number> {
  const map = new Map<string, number>()
  orderedPlugins.forEach((p, idx) => {
    map.set(p.id, idx + 1)
  })
  return map
}

/** 构造单条刮削候选的稳定缓存键。 */
export function buildScrapeCandidateKey(
  item: ScrapeMetadataItem,
  fallbackIndex: number,
): string {
  return `${item.plugin_id}:${item.external_id ?? `${item.title ?? ''}:${item.artist ?? ''}:${fallbackIndex}`}`
}

/** 按匹配度或源优先级对刮削候选排序。 */
export function sortScrapeCandidates(
  candidates: readonly ScrapeMetadataItem[],
  rankMap: ReadonlyMap<string, number>,
  mode: ScrapeSortMode,
): ScrapeMetadataItem[] {
  const rankOf = (pluginId: string) => rankMap.get(pluginId) ?? 999
  return [...candidates].sort((a, b) => {
    const ra = rankOf(a.plugin_id)
    const rb = rankOf(b.plugin_id)
    if (mode === 'priority_first') {
      if (ra !== rb) return ra - rb
      return (b.match_score ?? 0) - (a.match_score ?? 0)
    }
    // 综合匹配优先：将分差量化到 0.01（1%）避免浮点微小抖动掩盖用户配置的源优先级
    const sa = Math.round((a.match_score ?? 0) * 100)
    const sb = Math.round((b.match_score ?? 0) * 100)
    if (sb !== sa) return sb - sa
    return ra - rb
  })
}

/** 提取首条歌词候选的简短格式徽章文案。 */
export function formatLyricsBadge(
  cand: PluginLyricsCandidate | null | undefined,
): { label: string; isVerbatim: boolean } | null {
  if (!cand) return null
  if (cand.verbatim_lyrics?.trim()) {
    const fmt = (cand.format || 'verbatim').toUpperCase()
    return { label: `${fmt} 逐字`, isVerbatim: true }
  }
  if (cand.synced_lyrics?.trim()) {
    return { label: 'LRC 同步', isVerbatim: false }
  }
  if (cand.plain_lyrics?.trim()) {
    return { label: '纯文本', isVerbatim: false }
  }
  return null
}
