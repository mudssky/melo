import { useMutation, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  Download,
  Image as ImageIcon,
  Loader2,
  Music2,
  Search,
  Sparkles,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  createApiClient,
  type PluginSummary,
  type PluginTrack,
  type ScrapeMetadataItem,
  type ScrapePluginError,
  type ScrapeResolveResponse,
  unwrapApiData,
} from '../../api/client'
import { ModalShell } from '../../components/MotionPrimitives'
import { formatDuration, getErrorMessage } from '../../lib/format'
import {
  buildPluginRankMap,
  buildScrapeCandidateKey,
  formatLyricsBadge,
  loadScrapePreloadCount,
  SCRAPE_PRELOAD_OPTIONS,
  type ScrapeSortMode,
  saveScrapePreloadCount,
  sortScrapeCandidates,
} from './scrapePrefs'

interface PluginSearchModalProps {
  open: boolean
  orderedPlugins: PluginSummary[]
  onClose: () => void
  onNotify: (msg: string) => void
}

type LyricsPreviewTab = 'verbatim' | 'synced' | 'translated'

/**
 * 插件页居中宽模态试搜工作台（左列表 + 右详情双栏独立滚动，支持可配置前 N 条自动预加载与按源优先级排序）。
 *
 * # 参数
 * - `open`：是否打开弹窗
 * - `orderedPlugins`：已按优先级排序好的插件列表
 * - `onClose`：关闭弹窗回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PluginSearchModal({
  open,
  orderedPlugins,
  onClose,
  onNotify,
}: PluginSearchModalProps) {
  const queryClient = useQueryClient()
  const titleInputRef = useRef<HTMLInputElement | null>(null)
  const searchEpochRef = useRef(0)

  const enabledMetadataPlugins = useMemo(
    () =>
      orderedPlugins.filter(
        (p) => p.enabled !== false && p.capabilities.includes('metadata'),
      ),
    [orderedPlugins],
  )
  const enabledSourcePlugins = useMemo(
    () =>
      orderedPlugins.filter(
        (p) => p.enabled !== false && p.capabilities.includes('source'),
      ),
    [orderedPlugins],
  )
  const pluginRankMap = useMemo(
    () => buildPluginRankMap(orderedPlugins),
    [orderedPlugins],
  )

  const [modeOverride, setModeOverride] = useState<'scrape' | 'source' | null>(
    null,
  )
  const activeMode: 'scrape' | 'source' =
    modeOverride ??
    (enabledSourcePlugins.length > 0 && enabledMetadataPlugins.length === 0
      ? 'source'
      : 'scrape')

  const [query, setQuery] = useState('')
  const [artist, setArtist] = useState('')
  const [album, setAlbum] = useState('')
  const [selectedScrapePlugin, setSelectedScrapePlugin] = useState('')
  const [selectedSourcePlugin, setSelectedSourcePlugin] = useState('')
  const [sortMode, setSortMode] = useState<ScrapeSortMode>(
    'match_then_priority',
  )
  const [preloadCount, setPreloadCount] = useState<number>(() =>
    loadScrapePreloadCount(),
  )

  const [rawCandidates, setRawCandidates] = useState<ScrapeMetadataItem[]>([])
  const [scrapeErrors, setScrapeErrors] = useState<ScrapePluginError[]>([])
  const [selectedKey, setSelectedKey] = useState<string | null>(null)
  const [resolveCache, setResolveCache] = useState<
    Record<string, ScrapeResolveResponse>
  >({})
  const [resolvingKeys, setResolvingKeys] = useState<Record<string, boolean>>(
    {},
  )
  const [lyricsTab, setLyricsTab] = useState<LyricsPreviewTab>('verbatim')

  const [sourceTracks, setSourceTracks] = useState<PluginTrack[]>([])

  const sortedCandidates = useMemo(
    () => sortScrapeCandidates(rawCandidates, pluginRankMap, sortMode),
    [rawCandidates, pluginRankMap, sortMode],
  )

  const resolveCacheRef = useRef(resolveCache)
  resolveCacheRef.current = resolveCache
  const resolvingKeysRef = useRef(resolvingKeys)
  resolvingKeysRef.current = resolvingKeys

  // 打开弹窗时自动聚焦歌名输入框
  useEffect(() => {
    if (!open) return
    const timer = window.setTimeout(() => {
      titleInputRef.current?.focus()
    }, 60)
    return () => window.clearTimeout(timer)
  }, [open])

  const resolveCandidate = useCallback(
    async (
      item: ScrapeMetadataItem,
      key: string,
      epoch: number,
      silent: boolean,
    ) => {
      if (resolveCacheRef.current[key] || resolvingKeysRef.current[key]) {
        return
      }
      setResolvingKeys((prev) => ({ ...prev, [key]: true }))
      try {
        const api = createApiClient()
        const resp = await api.POST('/api/plugins/scrape/resolve', {
          body: {
            plugin_id: item.plugin_id,
            external_id: item.external_id ?? null,
            title: item.title || query.trim(),
            artist: item.artist ?? (artist.trim() || null),
            album: item.album ?? (album.trim() || null),
            duration_seconds: item.duration_seconds ?? null,
            cover_url: item.cover_url ?? null,
            fetch_cover: true,
            prefer_verbatim: true,
          },
        })
        const data = unwrapApiData(resp)
        if (searchEpochRef.current !== epoch) return
        setResolveCache((prev) => ({ ...prev, [key]: data }))
      } catch (err) {
        if (!silent && searchEpochRef.current === epoch) {
          onNotify(`加载详情失败：${getErrorMessage(err)}`)
        }
      } finally {
        setResolvingKeys((prev) => {
          if (!prev[key]) return prev
          const next = { ...prev }
          delete next[key]
          return next
        })
      }
    },
    [album, artist, onNotify, query],
  )

  // 自动预加载排序后的前 N 条候选详情（默认前 3 条）
  useEffect(() => {
    if (!open || activeMode !== 'scrape' || sortedCandidates.length === 0) {
      return
    }
    const epoch = searchEpochRef.current
    const targetCount = Math.min(preloadCount, sortedCandidates.length)
    for (let i = 0; i < targetCount; i++) {
      const item = sortedCandidates[i]
      if (!item) continue
      const key = buildScrapeCandidateKey(item, i)
      if (!resolveCacheRef.current[key] && !resolvingKeysRef.current[key]) {
        void resolveCandidate(item, key, epoch, true)
      }
    }
  }, [open, activeMode, sortedCandidates, preloadCount, resolveCandidate])

  const scrapeSearchMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/search', {
        body: {
          title: query.trim(),
          artist: artist.trim() || null,
          album: album.trim() || null,
          plugin_ids: selectedScrapePlugin ? [selectedScrapePlugin] : null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      const nextEpoch = searchEpochRef.current + 1
      searchEpochRef.current = nextEpoch
      const list = data.candidates ?? []
      setRawCandidates(list)
      setScrapeErrors(data.errors ?? [])
      setResolveCache({})
      setResolvingKeys({})
      setLyricsTab('verbatim')
      if (list.length > 0) {
        const sorted = sortScrapeCandidates(list, pluginRankMap, sortMode)
        const first = sorted[0]
        const firstKey = first ? buildScrapeCandidateKey(first, 0) : null
        setSelectedKey(firstKey)
        // 若关闭了预加载（0），仍自动解析首条供右侧详情区展示
        if (first && firstKey && preloadCount === 0) {
          void resolveCandidate(first, firstKey, nextEpoch, true)
        }
      } else {
        setSelectedKey(null)
        onNotify('未在已启用的元数据插件中搜到匹配候选')
      }
    },
    onError: (err) => {
      onNotify(`刮削试搜失败：${getErrorMessage(err)}`)
    },
  })

  const sourceSearchMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/search', {
        body: {
          plugin_id: selectedSourcePlugin || null,
          query: query.trim(),
          limit: 30,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      const tracks = data.tracks ?? []
      setSourceTracks(tracks)
      if (tracks.length === 0) {
        onNotify('未在插件音源中搜索到匹配曲目')
      }
    },
    onError: (err) => {
      onNotify(`插件搜歌失败：${getErrorMessage(err)}`)
    },
  })

  const importMutation = useMutation({
    mutationFn: async (track: PluginTrack) => {
      const pluginId = track.plugin_id ?? selectedSourcePlugin
      if (!pluginId) {
        throw new Error('缺少音源插件 ID')
      }
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/import', {
        body: {
          plugin_id: pluginId,
          track,
          preferred_quality: 'highest',
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      onNotify(
        `✓ 已收入本地曲库：${res.song.title}（封面：${res.embedded_cover ? '已内嵌' : '无'}，歌词：${res.embedded_lyrics ? '已内嵌' : '无'}）`,
      )
    },
    onError: (err) => {
      onNotify(`一键入库失败：${getErrorMessage(err)}`)
    },
  })

  const selectedPair = useMemo(() => {
    if (sortedCandidates.length === 0) return null
    for (let i = 0; i < sortedCandidates.length; i++) {
      const item = sortedCandidates[i]
      if (!item) continue
      const key = buildScrapeCandidateKey(item, i)
      if (key === selectedKey) return { item, key }
    }
    const first = sortedCandidates[0]
    if (!first) return null
    return { item: first, key: buildScrapeCandidateKey(first, 0) }
  }, [sortedCandidates, selectedKey])

  const selectedResolved = selectedPair
    ? (resolveCache[selectedPair.key] ?? null)
    : null
  const isSelectedLoading = selectedPair
    ? Boolean(resolvingKeys[selectedPair.key])
    : false
  const primaryLyrics = selectedResolved?.lyrics_candidates?.[0] ?? null
  const primaryLyricsBadge = formatLyricsBadge(primaryLyrics)

  const effectiveLyricsTab: LyricsPreviewTab = useMemo(() => {
    if (lyricsTab === 'verbatim' && primaryLyrics?.verbatim_lyrics?.trim()) {
      return 'verbatim'
    }
    if (
      lyricsTab === 'translated' &&
      primaryLyrics?.translated_lyrics?.trim()
    ) {
      return 'translated'
    }
    if (lyricsTab === 'synced' && primaryLyrics?.synced_lyrics?.trim()) {
      return 'synced'
    }
    if (primaryLyrics?.verbatim_lyrics?.trim()) return 'verbatim'
    if (primaryLyrics?.synced_lyrics?.trim()) return 'synced'
    if (primaryLyrics?.translated_lyrics?.trim()) return 'translated'
    return 'synced'
  }, [lyricsTab, primaryLyrics])

  const displayedLyricsText = useMemo(() => {
    if (!primaryLyrics) return ''
    if (effectiveLyricsTab === 'verbatim') {
      return primaryLyrics.verbatim_lyrics?.trim() ?? ''
    }
    if (effectiveLyricsTab === 'translated') {
      return primaryLyrics.translated_lyrics?.trim() ?? ''
    }
    return (
      primaryLyrics.synced_lyrics?.trim() ||
      primaryLyrics.plain_lyrics?.trim() ||
      ''
    )
  }, [effectiveLyricsTab, primaryLyrics])

  const handleSelectCandidate = (item: ScrapeMetadataItem, idx: number) => {
    const key = buildScrapeCandidateKey(item, idx)
    setSelectedKey(key)
    setLyricsTab('verbatim')
    if (!resolveCacheRef.current[key] && !resolvingKeysRef.current[key]) {
      void resolveCandidate(item, key, searchEpochRef.current, false)
    }
  }

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      ariaLabel="插件试搜工作台"
      backdropAriaLabel="关闭插件试搜弹窗"
      zIndexClassName="z-[55]"
      panelClassName="flex h-[min(84vh,760px)] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
      panelStyle={{ background: 'var(--bg-canvas)' }}
    >
      {/* Header */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-3"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex flex-wrap items-center gap-3">
          <div className="flex items-center gap-2 font-semibold">
            <Sparkles
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>插件试搜工作台</span>
          </div>

          <div
            className="inline-flex rounded-lg border p-0.5 text-xs"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-elevated)',
            }}
          >
            <button
              type="button"
              onClick={() => setModeOverride('scrape')}
              className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition-colors"
              style={{
                background:
                  activeMode === 'scrape' ? 'var(--bg-surface)' : 'transparent',
                color:
                  activeMode === 'scrape'
                    ? 'var(--text-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Sparkles className="h-3 w-3" />
              元数据/歌词 ({enabledMetadataPlugins.length})
            </button>
            <button
              type="button"
              onClick={() => setModeOverride('source')}
              className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 font-medium transition-colors"
              style={{
                background:
                  activeMode === 'source' ? 'var(--bg-surface)' : 'transparent',
                color:
                  activeMode === 'source'
                    ? 'var(--text-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Music2 className="h-3 w-3" />
              在线音源 ({enabledSourcePlugins.length})
            </button>
          </div>
        </div>

        <div className="flex items-center gap-2">
          {activeMode === 'scrape' && (
            <label className="inline-flex items-center gap-1.5 text-[11px]">
              <span style={{ color: 'var(--text-secondary)' }}>详情预加载</span>
              <select
                aria-label="详情预加载条数"
                value={preloadCount}
                onChange={(e) => {
                  const next = Number(e.target.value)
                  setPreloadCount(next)
                  saveScrapePreloadCount(next)
                }}
                className="h-7 rounded-md border px-2 text-[11px]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                {SCRAPE_PRELOAD_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </label>
          )}
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭插件试搜弹窗"
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* Fixed Search Bar */}
      {activeMode === 'scrape' ? (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (query.trim() && enabledMetadataPlugins.length > 0) {
              scrapeSearchMutation.mutate()
            }
          }}
          className="flex shrink-0 flex-wrap items-center gap-2 border-b px-4 py-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <select
            aria-label="选择刮削源插件"
            value={selectedScrapePlugin}
            onChange={(e) => setSelectedScrapePlugin(e.target.value)}
            className="h-8 rounded-md border px-2 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <option value="">聚合全部元数据插件</option>
            {enabledMetadataPlugins.map((p) => (
              <option key={p.id} value={p.id}>
                #{pluginRankMap.get(p.id) ?? '-'} {p.name}
              </option>
            ))}
          </select>

          <div className="relative flex min-w-[170px] flex-1 items-center">
            <Search
              className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              ref={titleInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="输入歌名（如：七里香、十年）…"
              className="h-8 w-full rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>

          <input
            value={artist}
            onChange={(e) => setArtist(e.target.value)}
            placeholder="艺人（可选）"
            className="h-8 w-[128px] rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />

          <input
            value={album}
            onChange={(e) => setAlbum(e.target.value)}
            placeholder="专辑（可选）"
            className="h-8 w-[128px] rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />

          <select
            aria-label="结果排序策略"
            value={sortMode}
            onChange={(e) => setSortMode(e.target.value as ScrapeSortMode)}
            className="h-8 rounded-md border px-2 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <option value="match_then_priority">
              匹配度优先 · 同分按源优先级
            </option>
            <option value="priority_first">严格按源优先级优先</option>
          </select>

          <button
            type="submit"
            disabled={
              scrapeSearchMutation.isPending ||
              !query.trim() ||
              enabledMetadataPlugins.length === 0
            }
            className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-50"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            {scrapeSearchMutation.isPending ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Search className="h-3.5 w-3.5" />
            )}
            试搜刮削
          </button>
        </form>
      ) : (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (query.trim() && enabledSourcePlugins.length > 0) {
              sourceSearchMutation.mutate()
            }
          }}
          className="flex shrink-0 flex-wrap items-center gap-2 border-b px-4 py-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <select
            aria-label="选择音源插件"
            value={selectedSourcePlugin}
            onChange={(e) => setSelectedSourcePlugin(e.target.value)}
            className="h-8 rounded-md border px-2 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <option value="">聚合所有已启用音源插件</option>
            {enabledSourcePlugins.map((p) => (
              <option key={p.id} value={p.id}>
                #{pluginRankMap.get(p.id) ?? '-'} {p.name}
              </option>
            ))}
          </select>

          <div className="relative flex min-w-[200px] flex-1 items-center">
            <Search
              className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              ref={titleInputRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="输入歌名或艺人，通过已加载 source 插件搜索…"
              className="h-8 w-full rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>

          <button
            type="submit"
            disabled={
              sourceSearchMutation.isPending ||
              !query.trim() ||
              enabledSourcePlugins.length === 0
            }
            className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-50"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            {sourceSearchMutation.isPending ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Search className="h-3.5 w-3.5" />
            )}
            插件搜歌
          </button>
        </form>
      )}

      {/* Main Content */}
      {activeMode === 'scrape' ? (
        <div
          className="grid min-h-0 flex-1 grid-cols-1 divide-y overflow-hidden md:grid-cols-12 md:divide-x md:divide-y-0"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          {/* Left: Compact Candidate List */}
          <div
            className="flex min-h-0 flex-col overflow-y-auto p-3 md:col-span-5"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            <div className="mb-2 flex items-center justify-between gap-2 text-[11px]">
              <span style={{ color: 'var(--text-secondary)' }}>
                候选列表 ({sortedCandidates.length})
              </span>
              {scrapeErrors.length > 0 && (
                <span
                  className="inline-flex items-center gap-1 text-[10.5px]"
                  style={{ color: '#d97706' }}
                  title={scrapeErrors
                    .map((e) => `${e.plugin_id}: ${e.message}`)
                    .join('\n')}
                >
                  <AlertTriangle className="h-3 w-3" />
                  {scrapeErrors.length} 源报错
                </span>
              )}
            </div>

            {enabledMetadataPlugins.length === 0 ? (
              <div
                className="flex flex-1 flex-col items-center justify-center gap-2 py-12 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Sparkles className="h-6 w-6 opacity-50" />
                <span>当前未启用任何声明 metadata 能力的刮削插件</span>
              </div>
            ) : scrapeSearchMutation.isPending ? (
              <div
                className="flex flex-1 items-center justify-center gap-2 py-12 text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Loader2 className="h-4 w-4 animate-spin" />
                正在并发查询已启用元数据插件…
              </div>
            ) : sortedCandidates.length === 0 ? (
              <div
                className="flex flex-1 flex-col items-center justify-center gap-2 py-12 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Search className="h-6 w-6 opacity-45" />
                <span>输入歌名并点击「试搜刮削」验证各源效果</span>
                <span className="text-[11px]">
                  支持自动预加载前 {preloadCount || 1} 条详情，点选秒切预览
                </span>
              </div>
            ) : (
              <div className="space-y-1.5">
                {sortedCandidates.map((item, idx) => {
                  const key = buildScrapeCandidateKey(item, idx)
                  const active = selectedPair?.key === key
                  const cached = resolveCache[key]
                  const loading = Boolean(resolvingKeys[key])
                  const rank = pluginRankMap.get(item.plugin_id)
                  const scorePct = Math.round((item.match_score ?? 0) * 100)
                  const lyrBadge = formatLyricsBadge(
                    cached?.lyrics_candidates?.[0],
                  )

                  return (
                    <button
                      key={key}
                      type="button"
                      onClick={() => handleSelectCandidate(item, idx)}
                      className="flex w-full items-center gap-2.5 rounded-lg border p-2 text-left transition"
                      style={{
                        background: active
                          ? 'var(--accent-soft)'
                          : 'var(--bg-surface)',
                        borderColor: active
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                      }}
                    >
                      {/* Mini Preloaded Cover Thumbnail */}
                      <div
                        className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-md border"
                        style={{
                          background: 'var(--bg-elevated)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        {cached?.cover_preview_data_url ? (
                          <img
                            src={cached.cover_preview_data_url}
                            alt=""
                            className="h-full w-full object-cover"
                          />
                        ) : loading ? (
                          <Loader2
                            className="h-3.5 w-3.5 animate-spin"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        ) : (
                          <ImageIcon
                            className="h-4 w-4 opacity-40"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        )}
                      </div>

                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-1.5">
                          <span className="truncate text-xs font-semibold">
                            {item.title || '未命名曲目'}
                          </span>
                          <span
                            className="font-mono-num shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                            style={{
                              background: 'var(--bg-elevated)',
                              color:
                                scorePct >= 85
                                  ? '#10b981'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            {scorePct}%
                          </span>
                        </div>

                        <div
                          className="mt-0.5 truncate text-[11px]"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {item.artist || '未知艺人'}
                          {item.album ? ` · ${item.album}` : ''}
                        </div>

                        <div className="mt-1 flex flex-wrap items-center gap-1 text-[10px]">
                          <span
                            className="rounded px-1.5 py-0.5 font-medium"
                            style={{
                              background: 'var(--bg-elevated)',
                              color: 'var(--accent-primary)',
                            }}
                          >
                            {rank != null ? `#${rank} ` : ''}
                            {item.plugin_name || item.plugin_id}
                          </span>
                          {item.year ? (
                            <span
                              className="font-mono-num"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {item.year}
                            </span>
                          ) : null}
                          {item.duration_seconds != null ? (
                            <span
                              className="font-mono-num"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {formatDuration(item.duration_seconds)}
                            </span>
                          ) : null}
                          {lyrBadge && (
                            <span
                              className="rounded px-1.5 py-0.5 font-mono-num"
                              style={{
                                background: lyrBadge.isVerbatim
                                  ? 'rgba(16, 185, 129, 0.14)'
                                  : 'var(--bg-elevated)',
                                color: lyrBadge.isVerbatim
                                  ? '#10b981'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              {lyrBadge.label}
                            </span>
                          )}
                        </div>
                      </div>
                    </button>
                  )
                })}
              </div>
            )}
          </div>

          {/* Right: Always-Visible Detail Preview */}
          <div className="flex min-h-0 flex-col overflow-y-auto p-4 md:col-span-7">
            {!selectedPair ? (
              <div
                className="flex flex-1 flex-col items-center justify-center gap-2 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Sparkles className="h-7 w-7 opacity-40" />
                <span>选择左侧候选曲目即可预览高清封面与逐字歌词</span>
              </div>
            ) : (
              <div className="space-y-4">
                {/* Cover + Metadata Header */}
                <div className="flex flex-col gap-4 sm:flex-row">
                  <div className="shrink-0">
                    {selectedResolved?.cover_preview_data_url ? (
                      <div className="space-y-1.5">
                        <img
                          src={selectedResolved.cover_preview_data_url}
                          alt={selectedPair.item.title || '专辑封面'}
                          className="h-32 w-32 rounded-xl border object-cover shadow-sm"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        />
                        {selectedResolved.cover_width != null &&
                          selectedResolved.cover_height != null && (
                            <div
                              className="font-mono-num text-center text-[11px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {selectedResolved.cover_width}×
                              {selectedResolved.cover_height}
                              {selectedResolved.cover_mime
                                ? ` · ${selectedResolved.cover_mime.replace('image/', '').toUpperCase()}`
                                : ''}
                            </div>
                          )}
                      </div>
                    ) : (
                      <div
                        className="flex h-32 w-32 flex-col items-center justify-center gap-1.5 rounded-xl border text-[11px]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        {isSelectedLoading ? (
                          <>
                            <Loader2 className="h-4 w-4 animate-spin" />
                            <span>抓取封面中…</span>
                          </>
                        ) : (
                          <>
                            <ImageIcon className="h-5 w-5 opacity-45" />
                            <span>暂无封面</span>
                          </>
                        )}
                      </div>
                    )}
                  </div>

                  <div className="min-w-0 flex-1 space-y-2">
                    <div className="flex flex-wrap items-center gap-2">
                      <h3 className="text-base font-semibold">
                        {selectedPair.item.title || '未命名曲目'}
                      </h3>
                      <span
                        className="rounded px-2 py-0.5 text-[11px] font-medium"
                        style={{
                          background: 'var(--accent-soft)',
                          color: 'var(--accent-primary)',
                        }}
                      >
                        #{pluginRankMap.get(selectedPair.item.plugin_id) ?? '-'}{' '}
                        {selectedPair.item.plugin_name ||
                          selectedPair.item.plugin_id}
                      </span>
                    </div>

                    <dl className="grid grid-cols-2 gap-x-4 gap-y-1.5 text-xs">
                      <div>
                        <dt style={{ color: 'var(--text-muted)' }}>艺人</dt>
                        <dd className="truncate font-medium">
                          {selectedPair.item.artist || '—'}
                        </dd>
                      </div>
                      <div>
                        <dt style={{ color: 'var(--text-muted)' }}>专辑</dt>
                        <dd className="truncate font-medium">
                          {selectedPair.item.album || '—'}
                        </dd>
                      </div>
                      <div>
                        <dt style={{ color: 'var(--text-muted)' }}>发行时间</dt>
                        <dd className="font-mono-num">
                          {selectedPair.item.release_date ||
                            selectedPair.item.year ||
                            '—'}
                        </dd>
                      </div>
                      <div>
                        <dt style={{ color: 'var(--text-muted)' }}>时长</dt>
                        <dd className="font-mono-num">
                          {selectedPair.item.duration_seconds != null
                            ? formatDuration(selectedPair.item.duration_seconds)
                            : '—'}
                        </dd>
                      </div>
                      {(selectedPair.item.composer ||
                        selectedPair.item.lyricist) && (
                        <>
                          <div>
                            <dt style={{ color: 'var(--text-muted)' }}>作曲</dt>
                            <dd className="truncate">
                              {selectedPair.item.composer || '—'}
                            </dd>
                          </div>
                          <div>
                            <dt style={{ color: 'var(--text-muted)' }}>作词</dt>
                            <dd className="truncate">
                              {selectedPair.item.lyricist || '—'}
                            </dd>
                          </div>
                        </>
                      )}
                    </dl>
                  </div>
                </div>

                {/* Lyrics Preview Card */}
                <div
                  className="rounded-xl border p-3"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5 text-xs">
                      <span className="font-medium">歌词预览</span>
                      {selectedResolved?.selected_lyrics_plugin_id && (
                        <span
                          className="rounded px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            background: 'var(--bg-elevated)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          源：{selectedResolved.selected_lyrics_plugin_id}
                        </span>
                      )}
                      {primaryLyricsBadge && (
                        <span
                          className="font-mono-num rounded px-1.5 py-0.5 text-[10.5px] font-medium"
                          style={{
                            background: primaryLyricsBadge.isVerbatim
                              ? 'rgba(16, 185, 129, 0.14)'
                              : 'var(--accent-soft)',
                            color: primaryLyricsBadge.isVerbatim
                              ? '#10b981'
                              : 'var(--accent-primary)',
                          }}
                        >
                          {primaryLyricsBadge.label}
                        </span>
                      )}
                    </div>

                    {primaryLyrics && (
                      <div className="flex items-center gap-1 text-[11px]">
                        {primaryLyrics.verbatim_lyrics?.trim() && (
                          <button
                            type="button"
                            onClick={() => setLyricsTab('verbatim')}
                            className="rounded px-2 py-0.5 font-medium"
                            style={{
                              background:
                                effectiveLyricsTab === 'verbatim'
                                  ? 'var(--accent-soft)'
                                  : 'transparent',
                              color:
                                effectiveLyricsTab === 'verbatim'
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            逐字原文
                          </button>
                        )}
                        {primaryLyrics.synced_lyrics?.trim() && (
                          <button
                            type="button"
                            onClick={() => setLyricsTab('synced')}
                            className="rounded px-2 py-0.5 font-medium"
                            style={{
                              background:
                                effectiveLyricsTab === 'synced'
                                  ? 'var(--accent-soft)'
                                  : 'transparent',
                              color:
                                effectiveLyricsTab === 'synced'
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            标准 LRC
                          </button>
                        )}
                        {primaryLyrics.translated_lyrics?.trim() && (
                          <button
                            type="button"
                            onClick={() => setLyricsTab('translated')}
                            className="rounded px-2 py-0.5 font-medium"
                            style={{
                              background:
                                effectiveLyricsTab === 'translated'
                                  ? 'var(--accent-soft)'
                                  : 'transparent',
                              color:
                                effectiveLyricsTab === 'translated'
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            译文
                          </button>
                        )}
                      </div>
                    )}
                  </div>

                  {isSelectedLoading && !selectedResolved ? (
                    <div
                      className="flex items-center justify-center gap-2 py-10 text-xs"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      <Loader2 className="h-4 w-4 animate-spin" />
                      正在拉取精准歌词与高清封面…
                    </div>
                  ) : displayedLyricsText ? (
                    <pre
                      className="max-h-[300px] overflow-y-auto whitespace-pre-wrap rounded-lg border p-3 font-mono text-[11px] leading-relaxed"
                      style={{
                        background: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      {displayedLyricsText}
                    </pre>
                  ) : (
                    <div
                      className="py-8 text-center text-xs"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      该候选未返回可用歌词
                    </div>
                  )}

                  {selectedResolved && selectedResolved.errors.length > 0 && (
                    <div
                      className="mt-2 rounded-md border px-2.5 py-1.5 text-[11px]"
                      style={{
                        background: 'rgba(245, 158, 11, 0.08)',
                        borderColor: 'rgba(245, 158, 11, 0.35)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      {selectedResolved.errors
                        .map((e) => `${e.plugin_id}: ${e.message}`)
                        .join('；')}
                    </div>
                  )}
                </div>
              </div>
            )}
          </div>
        </div>
      ) : (
        /* Online Source Search Panel */
        <div className="min-h-0 flex-1 overflow-y-auto p-4">
          {enabledSourcePlugins.length === 0 ? (
            <div
              className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs"
              style={{ color: 'var(--text-secondary)' }}
            >
              <Music2 className="h-7 w-7 opacity-45" />
              <div>当前未启用声明 source 能力的在线音源插件</div>
              <div style={{ color: 'var(--text-muted)' }}>
                如需测试元数据、高清封面与逐字歌词刮削，请切换到顶部的「元数据/歌词」模式。
              </div>
            </div>
          ) : sourceTracks.length === 0 ? (
            <div
              className="flex h-full flex-col items-center justify-center gap-2 text-center text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              <Search className="h-6 w-6 opacity-45" />
              <span>输入歌名或艺人，通过已启用 source 插件搜索并一键入库</span>
            </div>
          ) : (
            <div className="space-y-2">
              {sourceTracks.map((track) => (
                <div
                  key={`${track.plugin_id ?? 'p'}-${track.id}`}
                  className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="min-w-0">
                    <div className="truncate font-medium">{track.title}</div>
                    <div
                      className="truncate text-xs"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {track.artist || '未知艺人'}
                      {track.album ? ` · ${track.album}` : ''}
                      {track.plugin_id ? ` · 来源 ${track.plugin_id}` : ''}
                    </div>
                  </div>
                  <button
                    type="button"
                    disabled={importMutation.isPending}
                    onClick={() => importMutation.mutate(track)}
                    className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium"
                    style={{
                      background: 'var(--accent-primary)',
                      color: '#fff',
                    }}
                  >
                    <Download className="h-3.5 w-3.5" />
                    一键收入本地曲库
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </ModalShell>
  )
}
