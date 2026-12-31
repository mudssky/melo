import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ArrowLeft,
  Compass,
  Download,
  ListMusic,
  Loader2,
  Music2,
  Play,
  Puzzle,
  RefreshCw,
  Tag,
  Trophy,
} from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import {
  buildPluginImageUrl,
  createApiClient,
  type PluginSummary,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'
import { formatDuration, getErrorMessage } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import { sortPluginsByPriority } from './scrapePrefs'

type DiscoverDetailResponse = components['schemas']['DiscoverDetailResponse']
type PluginTrack = components['schemas']['PluginTrack']

interface DiscoverViewProps {
  onOpenPlugins: () => void
  onNotify: (msg: string) => void
}

type DiscoverTab = 'top_lists' | 'sheets'

interface ActiveDetailTarget {
  kind: 'top_list' | 'sheet'
  id: string
  fallbackTitle: string
  fallbackCover?: string | null
  fallbackDescription?: string | null
}

function formatPlayCount(count?: number | null): string | null {
  if (!count || count <= 0) return null
  if (count >= 100_000_000) return `${(count / 100_000_000).toFixed(1)}亿`
  if (count >= 10_000) return `${(count / 10_000).toFixed(1)}万`
  return String(count)
}

function normalizeTrackMatchText(raw?: string | null): string {
  return (raw ?? '')
    .trim()
    .toLowerCase()
    .replace(/[\s\-_()[\]（）【】·.,'"!?！？]/g, '')
}

function DiscoverCover({
  pluginId,
  coverUrl,
  alt,
  className,
}: {
  pluginId: string
  coverUrl?: string | null
  alt: string
  className: string
}) {
  const [failedUrl, setFailedUrl] = useState<string | null>(null)
  const proxied = useMemo(
    () => buildPluginImageUrl(pluginId, coverUrl),
    [pluginId, coverUrl],
  )
  const failed = Boolean(proxied && failedUrl === proxied)

  if (!proxied || failed) {
    return (
      <div
        className={`flex items-center justify-center ${className}`}
        style={{
          background: 'var(--bg-elevated)',
          color: 'var(--text-muted)',
        }}
      >
        <Music2 className="h-6 w-6 opacity-50" />
      </div>
    )
  }

  return (
    <img
      src={proxied}
      alt={alt}
      loading="lazy"
      onError={() => setFailedUrl(proxied)}
      className={`object-cover ${className}`}
    />
  )
}

/**
 * 类书源插件「发现页」视图：
 * - 多源切换（仅展示已启用且声明 `discover` 能力的插件，按优先级排序）；
 * - 支持「排行榜」分组浏览与「推荐歌单」分类标签筛选 + 分页浏览；
 * - 详情页支持三段式试听降级（当前插件 `source` → 本地曲库同名同艺人匹配直播 → 其它已启用 `source` 插件 → 温和提示）；
 * - 支持一键将榜单/歌单中本地曲库已收录的曲目保存为本地静态歌单。
 *
 * # 参数
 * - `onOpenPlugins`：跳转到插件管理页回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DiscoverView({ onOpenPlugins, onNotify }: DiscoverViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)

  const [selectedPluginId, setSelectedPluginId] = useState<string>('')
  const [activeTab, setActiveTab] = useState<DiscoverTab>('top_lists')
  const [selectedTag, setSelectedTag] = useState<string>('')
  const [tagsExpanded, setTagsExpanded] = useState(false)
  const [sheetsPage, setSheetsPage] = useState(1)
  const [detailTarget, setDetailTarget] = useState<ActiveDetailTarget | null>(
    null,
  )
  const [detailPage, setDetailPage] = useState(1)
  const [auditioningKey, setAuditioningKey] = useState<string | null>(null)
  const [refreshing, setRefreshing] = useState(false)

  const { data: pluginList, isLoading: pluginsLoading } = useQuery({
    queryKey: ['plugins-list'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/plugins')
      return unwrapApiData(resp)
    },
  })

  const discoverPlugins = useMemo<PluginSummary[]>(() => {
    const all = pluginList?.plugins ?? []
    return sortPluginsByPriority(
      all.filter((p) => p.enabled && p.capabilities.includes('discover')),
    )
  }, [pluginList?.plugins])

  const sourcePlugins = useMemo<PluginSummary[]>(() => {
    const all = pluginList?.plugins ?? []
    return sortPluginsByPriority(
      all.filter((p) => p.enabled && p.capabilities.includes('source')),
    )
  }, [pluginList?.plugins])

  const activePlugin = useMemo(
    () =>
      discoverPlugins.find((p) => p.id === selectedPluginId) ??
      discoverPlugins[0] ??
      null,
    [discoverPlugins, selectedPluginId],
  )
  const activePluginId = activePlugin?.id ?? ''

  useEffect(() => {
    if (
      activePluginId &&
      (!selectedPluginId ||
        !discoverPlugins.some((p) => p.id === selectedPluginId))
    ) {
      setSelectedPluginId(activePluginId)
    }
  }, [activePluginId, selectedPluginId, discoverPlugins])

  const {
    data: topListsData,
    isLoading: topListsLoading,
    isError: topListsError,
    error: topListsErrObj,
  } = useQuery({
    queryKey: ['plugin-discover-top-lists', activePluginId],
    enabled:
      Boolean(activePluginId) && activeTab === 'top_lists' && !detailTarget,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/discover/top-lists', {
        body: { plugin_id: activePluginId },
      })
      return unwrapApiData(resp)
    },
    staleTime: 5 * 60_000,
    retry: false,
  })

  const { data: tagsData } = useQuery({
    queryKey: ['plugin-discover-sheet-tags', activePluginId],
    enabled: Boolean(activePluginId) && activeTab === 'sheets' && !detailTarget,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/discover/sheets/tags', {
        body: { plugin_id: activePluginId },
      })
      return unwrapApiData(resp)
    },
    staleTime: 30 * 60_000,
    retry: false,
  })

  const {
    data: sheetsData,
    isLoading: sheetsLoading,
    isError: sheetsError,
    error: sheetsErrObj,
  } = useQuery({
    queryKey: [
      'plugin-discover-sheets',
      activePluginId,
      selectedTag,
      sheetsPage,
    ],
    enabled: Boolean(activePluginId) && activeTab === 'sheets' && !detailTarget,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/discover/sheets', {
        body: {
          plugin_id: activePluginId,
          tag: selectedTag || null,
          page: sheetsPage,
          limit: 24,
        },
      })
      return unwrapApiData(resp)
    },
    staleTime: 5 * 60_000,
    retry: false,
  })

  const {
    data: detailData,
    isLoading: detailLoading,
    isError: detailError,
    error: detailErrObj,
  } = useQuery<DiscoverDetailResponse>({
    queryKey: [
      'plugin-discover-detail',
      activePluginId,
      detailTarget?.kind,
      detailTarget?.id,
      detailPage,
    ],
    enabled: Boolean(activePluginId && detailTarget),
    queryFn: async () => {
      if (!detailTarget) throw new Error('no_detail_target')
      const api = createApiClient()
      const endpoint =
        detailTarget.kind === 'top_list'
          ? '/api/plugins/discover/top-lists/detail'
          : '/api/plugins/discover/sheets/detail'
      const resp = await api.POST(endpoint, {
        body: {
          plugin_id: activePluginId,
          id: detailTarget.id,
          page: detailPage,
          limit: 50,
        },
      })
      return unwrapApiData(resp)
    },
    staleTime: 5 * 60_000,
    retry: false,
  })

  const importTrackMutation = useMutation({
    mutationFn: async (input: { pluginId: string; track: PluginTrack }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/import', {
        body: {
          plugin_id: input.pluginId,
          track: input.track,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
      onNotify(`✓ 已收入本地曲库：${res.song.title}`)
    },
    onError: (err) => {
      onNotify(`收入曲库失败：${getErrorMessage(err)}`)
    },
  })

  const saveLocalPlaylistMutation = useMutation({
    mutationFn: async (input: { name: string; tracks: PluginTrack[] }) => {
      const api = createApiClient()
      const matchedIds: number[] = []
      const seen = new Set<number>()
      const candidates = input.tracks.slice(0, 60)

      for (const track of candidates) {
        const resp = await api.GET('/api/library/search', {
          params: { query: { query: track.title, limit: 8 } },
        })
        const songs = unwrapApiData(resp).items
        const targetTitle = normalizeTrackMatchText(track.title)
        const targetArtist = normalizeTrackMatchText(track.artist)
        const hit =
          songs.find((s) => {
            const st = normalizeTrackMatchText(s.title)
            const sa = normalizeTrackMatchText(s.artist)
            const titleOk =
              st === targetTitle ||
              st.includes(targetTitle) ||
              targetTitle.includes(st)
            const artistOk =
              !targetArtist ||
              !sa ||
              sa === targetArtist ||
              sa.includes(targetArtist) ||
              targetArtist.includes(sa)
            return titleOk && artistOk
          }) ?? null
        if (hit && !seen.has(hit.id)) {
          seen.add(hit.id)
          matchedIds.push(hit.id)
        }
      }

      if (matchedIds.length === 0) {
        return { name: input.name, matched: 0, total: candidates.length }
      }

      const importResp = await api.POST('/api/playlists/import', {
        body: {
          name: input.name,
          description: `由发现页「${input.name}」匹配本地曲库导入`,
          song_ids: matchedIds,
          conflict_strategy: 'rename',
        },
      })
      const created = unwrapApiData(importResp)
      return {
        name: created.name,
        matched: created.imported_count,
        total: candidates.length,
      }
    },
    onSuccess: (res) => {
      if (res.matched === 0) {
        onNotify(`本地曲库暂未命中该列表中的曲目（已检索 ${res.total} 首）`)
        return
      }
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(
        `✓ 已从本地曲库匹配 ${res.matched}/${res.total} 首并保存为歌单「${res.name}」`,
      )
    },
    onError: (err) => {
      onNotify(`保存歌单失败：${getErrorMessage(err)}`)
    },
  })

  /**
   * 三段式试听降级：
   * 1. 若当前发现插件同时具备 `source` 能力：直接缓存流并通知结果；
   * 2. 否则先匹配本地曲库同名同艺人曲目直接播放；
   * 3. 本地未命中且存在其它已启用 `source` 插件时，跨源搜歌并提示可收入曲库；
   * 4. 均未命中则温和提示。
   */
  const handleAuditionTrack = async (track: PluginTrack, rowKey: string) => {
    setAuditioningKey(rowKey)
    try {
      const api = createApiClient()
      const currentHasSource =
        activePlugin?.capabilities.includes('source') ?? false

      if (currentHasSource && activePluginId) {
        const resp = await api.POST('/api/plugins/stream/cache', {
          body: {
            plugin_id: activePluginId,
            track_id: track.id,
          },
        })
        unwrapApiData(resp)
        onNotify(
          `✓ 已通过「${activePlugin?.name}」缓存音源，可直接收入曲库播放`,
        )
        return
      }

      // 优先匹配本地曲库直接播
      const searchResp = await api.GET('/api/library/search', {
        params: { query: { query: track.title, limit: 10 } },
      })
      const localSongs = unwrapApiData(searchResp).items
      const targetTitle = normalizeTrackMatchText(track.title)
      const targetArtist = normalizeTrackMatchText(track.artist)
      const localHit =
        localSongs.find((s) => {
          const st = normalizeTrackMatchText(s.title)
          const sa = normalizeTrackMatchText(s.artist)
          const titleOk =
            st === targetTitle ||
            st.includes(targetTitle) ||
            targetTitle.includes(st)
          const artistOk =
            !targetArtist ||
            !sa ||
            sa === targetArtist ||
            sa.includes(targetArtist) ||
            targetArtist.includes(sa)
          return titleOk && artistOk
        }) ?? null

      if (localHit) {
        playFromList(
          [
            {
              id: localHit.id,
              title: localHit.title,
              artist: localHit.artist ?? '未知艺人',
              album: localHit.album ?? '',
              durationSeconds: localHit.duration_seconds ?? null,
            },
          ],
          0,
          `发现页 · ${detailTarget?.fallbackTitle ?? '试听'}`,
        )
        onNotify(`▶ 已匹配本地曲库开始播放：${localHit.title}`)
        return
      }

      // 回落其它已启用的 source 插件跨源匹配
      if (sourcePlugins.length > 0) {
        const fallbackPlugin = sourcePlugins[0]
        const pluginSearch = await api.POST('/api/plugins/search', {
          body: {
            plugin_id: fallbackPlugin.id,
            query: track.title,
            artist: track.artist ?? null,
            limit: 5,
          },
        })
        const found = unwrapApiData(pluginSearch)
        const best = (found.tracks ?? [])[0]
        if (best) {
          const cached = await api.POST('/api/plugins/stream/cache', {
            body: {
              plugin_id: fallbackPlugin.id,
              track_id: best.id,
            },
          })
          unwrapApiData(cached)
          onNotify(
            `✓ 本地未收录，已通过「${fallbackPlugin.name}」匹配并缓存音源：${best.title}`,
          )
          return
        }
      }

      onNotify(
        `本地曲库暂未收录「${track.title}」，且当前未启用可播放音源（source）插件`,
      )
    } catch (err) {
      onNotify(`试听失败：${getErrorMessage(err)}`)
    } finally {
      setAuditioningKey(null)
    }
  }

  const handleSelectPlugin = (pluginId: string) => {
    setSelectedPluginId(pluginId)
    setDetailTarget(null)
    setSelectedTag('')
    setSheetsPage(1)
    setDetailPage(1)
  }

  const handleRefresh = async () => {
    if (!activePluginId || refreshing) return
    setRefreshing(true)
    try {
      const api = createApiClient()
      if (detailTarget) {
        const endpoint =
          detailTarget.kind === 'top_list'
            ? '/api/plugins/discover/top-lists/detail'
            : '/api/plugins/discover/sheets/detail'
        const resp = await api.POST(endpoint, {
          body: {
            plugin_id: activePluginId,
            id: detailTarget.id,
            page: detailPage,
            limit: 50,
            force_refresh: true,
          },
        })
        queryClient.setQueryData(
          [
            'plugin-discover-detail',
            activePluginId,
            detailTarget.kind,
            detailTarget.id,
            detailPage,
          ],
          unwrapApiData(resp),
        )
      } else if (activeTab === 'top_lists') {
        const resp = await api.POST('/api/plugins/discover/top-lists', {
          body: { plugin_id: activePluginId, force_refresh: true },
        })
        queryClient.setQueryData(
          ['plugin-discover-top-lists', activePluginId],
          unwrapApiData(resp),
        )
      } else {
        const resp = await api.POST('/api/plugins/discover/sheets', {
          body: {
            plugin_id: activePluginId,
            tag: selectedTag || null,
            page: sheetsPage,
            limit: 24,
            force_refresh: true,
          },
        })
        queryClient.setQueryData(
          ['plugin-discover-sheets', activePluginId, selectedTag, sheetsPage],
          unwrapApiData(resp),
        )
      }
      onNotify('✓ 已强制刷新最新数据并更新服务端缓存')
    } catch (err) {
      onNotify(`刷新失败：${getErrorMessage(err)}`)
    } finally {
      setRefreshing(false)
    }
  }

  if (pluginsLoading) {
    return (
      <section className="flex flex-1 items-center justify-center p-6 text-xs text-[var(--text-muted)]">
        <Loader2 className="mr-2 h-4 w-4 animate-spin" />
        正在加载发现源插件…
      </section>
    )
  }

  if (discoverPlugins.length === 0) {
    return (
      <section className="flex flex-1 flex-col items-center justify-center p-6 text-center">
        <div
          className="max-w-md rounded-2xl border p-6"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <Compass
            className="mx-auto mb-3 h-10 w-10"
            style={{ color: 'var(--accent-primary)' }}
          />
          <h2 className="mb-1.5 text-base font-semibold">
            尚未启用支持「发现页」的插件
          </h2>
          <p
            className="mb-4 text-xs leading-relaxed"
            style={{ color: 'var(--text-secondary)' }}
          >
            发现页通过声明了 <code>discover</code> 能力的 QuickJS
            插件提供排行榜与推荐歌单浏览。你现有的元数据/歌词刮削插件不受影响，升级安装带发现能力的插件包后即可在此逛榜单和歌单。
          </p>
          <button
            type="button"
            onClick={onOpenPlugins}
            className="melo-pressable inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-xs font-medium"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            <Puzzle className="h-3.5 w-3.5" />
            <span>前往插件管理</span>
          </button>
        </div>
      </section>
    )
  }

  return (
    <section className="melo-view-enter flex flex-1 flex-col overflow-hidden">
      {/* Top Toolbar */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          background: 'var(--bg-canvas)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex flex-wrap items-center gap-2">
          {detailTarget ? (
            <button
              type="button"
              onClick={() => {
                setDetailTarget(null)
                setDetailPage(1)
              }}
              className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <ArrowLeft className="h-3.5 w-3.5" />
              <span>返回发现页</span>
            </button>
          ) : (
            <div
              className="inline-flex rounded-lg border p-0.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <button
                type="button"
                onClick={() => setActiveTab('top_lists')}
                className="inline-flex items-center gap-1.5 rounded-md px-3 py-1 text-xs font-medium transition"
                style={{
                  background:
                    activeTab === 'top_lists'
                      ? 'var(--accent-soft)'
                      : 'transparent',
                  color:
                    activeTab === 'top_lists'
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                }}
              >
                <Trophy className="h-3.5 w-3.5" />
                <span>排行榜</span>
              </button>
              <button
                type="button"
                onClick={() => setActiveTab('sheets')}
                className="inline-flex items-center gap-1.5 rounded-md px-3 py-1 text-xs font-medium transition"
                style={{
                  background:
                    activeTab === 'sheets'
                      ? 'var(--accent-soft)'
                      : 'transparent',
                  color:
                    activeTab === 'sheets'
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                }}
              >
                <ListMusic className="h-3.5 w-3.5" />
                <span>推荐歌单</span>
              </button>
            </div>
          )}

          {/* Plugin Source Selector */}
          <div className="flex flex-wrap items-center gap-1">
            {discoverPlugins.map((plugin) => {
              const selected = plugin.id === activePluginId
              return (
                <button
                  key={plugin.id}
                  type="button"
                  onClick={() => handleSelectPlugin(plugin.id)}
                  className="rounded-full border px-2.5 py-1 text-xs transition"
                  style={{
                    background: selected
                      ? 'var(--text-primary)'
                      : 'var(--bg-surface)',
                    borderColor: selected
                      ? 'var(--text-primary)'
                      : 'var(--border-subtle)',
                    color: selected
                      ? 'var(--bg-surface)'
                      : 'var(--text-secondary)',
                  }}
                >
                  {plugin.name}
                </button>
              )
            })}
          </div>
        </div>

        <button
          type="button"
          disabled={refreshing}
          onClick={() => void handleRefresh()}
          className="inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <RefreshCw
            className={`h-3.5 w-3.5 ${refreshing ? 'animate-spin' : ''}`}
          />
          <span>{refreshing ? '刷新中…' : '刷新'}</span>
        </button>
      </div>

      {/* Main Content */}
      <div className="flex-1 overflow-y-auto p-4 md:p-5">
        <div className="mx-auto w-full max-w-[1180px] space-y-5">
          {detailTarget ? (
            /* Detail View (Top List or Sheet) */
            <div className="space-y-4">
              <div
                className="flex flex-wrap items-start gap-4 rounded-xl border p-4"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <DiscoverCover
                  pluginId={activePluginId}
                  coverUrl={detailData?.cover_url ?? detailTarget.fallbackCover}
                  alt={detailData?.title || detailTarget.fallbackTitle}
                  className="h-28 w-28 shrink-0 rounded-lg"
                />
                <div className="min-w-0 flex-1 space-y-2">
                  <div className="flex flex-wrap items-center gap-2">
                    <h2 className="text-lg font-semibold">
                      {detailData?.title || detailTarget.fallbackTitle}
                    </h2>
                    <span
                      className="rounded px-2 py-0.5 text-[11px]"
                      style={{
                        background: 'var(--accent-soft)',
                        color: 'var(--accent-primary)',
                      }}
                    >
                      {activePlugin?.name}
                    </span>
                  </div>
                  {(detailData?.artist || detailData?.play_count) && (
                    <div
                      className="flex flex-wrap items-center gap-3 text-xs"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {detailData.artist && (
                        <span>创建者：{detailData.artist}</span>
                      )}
                      {formatPlayCount(detailData.play_count) && (
                        <span>
                          播放量：{formatPlayCount(detailData.play_count)}
                        </span>
                      )}
                    </div>
                  )}
                  {(detailData?.description ??
                    detailTarget.fallbackDescription) && (
                    <p
                      className="line-clamp-2 text-xs leading-relaxed"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      {detailData?.description ??
                        detailTarget.fallbackDescription}
                    </p>
                  )}
                  <div className="flex flex-wrap items-center gap-2 pt-1">
                    <button
                      type="button"
                      disabled={
                        saveLocalPlaylistMutation.isPending ||
                        !detailData?.tracks?.length
                      }
                      onClick={() => {
                        if (!detailData?.tracks?.length) return
                        saveLocalPlaylistMutation.mutate({
                          name: detailData.title || detailTarget.fallbackTitle,
                          tracks: detailData.tracks,
                        })
                      }}
                      className="melo-pressable inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                      style={{
                        background: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-primary)',
                      }}
                    >
                      <ListMusic className="h-3.5 w-3.5" />
                      <span>
                        {saveLocalPlaylistMutation.isPending
                          ? '正在匹配本地曲库…'
                          : '匹配本地曲库建为歌单'}
                      </span>
                    </button>
                  </div>
                </div>
              </div>

              {detailLoading ? (
                <div className="flex items-center justify-center py-12 text-xs text-[var(--text-muted)]">
                  <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                  正在加载曲目列表…
                </div>
              ) : detailError ? (
                <div
                  className="rounded-xl border p-4 text-xs"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'rgba(239, 68, 68, 0.35)',
                    color: '#dc2626',
                  }}
                >
                  加载详情失败：{getErrorMessage(detailErrObj)}
                </div>
              ) : (detailData?.tracks?.length ?? 0) === 0 ? (
                <div
                  className="rounded-xl border border-dashed p-8 text-center text-xs"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  该列表暂无曲目数据。
                </div>
              ) : (
                <div
                  className="overflow-hidden rounded-xl border"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="divide-y divide-[var(--border-subtle)]">
                    {(detailData?.tracks ?? []).map((track, idx) => {
                      const rowKey = `${track.id}-${idx}`
                      const isAuditioning = auditioningKey === rowKey
                      const canDirectImport =
                        activePlugin?.capabilities.includes('source') ?? false
                      return (
                        <div
                          key={rowKey}
                          className="flex items-center gap-3 px-3.5 py-2.5 text-xs transition hover:bg-[var(--bg-hover)]"
                        >
                          <span
                            className="font-mono-num w-6 shrink-0 text-right text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {(detailPage - 1) * 50 + idx + 1}
                          </span>
                          <DiscoverCover
                            pluginId={activePluginId}
                            coverUrl={track.cover_url}
                            alt={track.title}
                            className="h-9 w-9 shrink-0 rounded"
                          />
                          <div className="min-w-0 flex-1">
                            <div className="truncate font-medium">
                              {track.title}
                            </div>
                            <div
                              className="truncate text-[11px]"
                              style={{ color: 'var(--text-secondary)' }}
                            >
                              {track.artist || '未知艺人'}
                              {track.album ? ` · ${track.album}` : ''}
                            </div>
                          </div>
                          {track.duration_seconds != null &&
                            track.duration_seconds > 0 && (
                              <span
                                className="font-mono-num hidden shrink-0 text-[11px] sm:inline"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {formatDuration(track.duration_seconds)}
                              </span>
                            )}
                          <div className="flex shrink-0 items-center gap-1.5">
                            <button
                              type="button"
                              disabled={isAuditioning}
                              onClick={() =>
                                void handleAuditionTrack(track, rowKey)
                              }
                              className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] hover:bg-[var(--bg-elevated)] disabled:opacity-50"
                              style={{
                                borderColor: 'var(--border-subtle)',
                                color: 'var(--text-primary)',
                              }}
                              title="优先试听音源或匹配本地曲库直接播放"
                            >
                              {isAuditioning ? (
                                <Loader2 className="h-3 w-3 animate-spin" />
                              ) : (
                                <Play className="h-3 w-3" />
                              )}
                              <span>试听</span>
                            </button>
                            {canDirectImport && (
                              <button
                                type="button"
                                disabled={importTrackMutation.isPending}
                                onClick={() =>
                                  importTrackMutation.mutate({
                                    pluginId: activePluginId,
                                    track,
                                  })
                                }
                                className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] hover:bg-[var(--bg-elevated)] disabled:opacity-50"
                                style={{
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                <Download className="h-3 w-3" />
                                <span>入库</span>
                              </button>
                            )}
                          </div>
                        </div>
                      )
                    })}
                  </div>
                  {(detailPage > 1 || detailData?.has_more) && (
                    <div
                      className="flex items-center justify-between border-t px-4 py-2.5 text-xs"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <button
                        type="button"
                        disabled={detailPage <= 1}
                        onClick={() => setDetailPage((p) => Math.max(1, p - 1))}
                        className="rounded border px-3 py-1 disabled:opacity-40"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        上一页
                      </button>
                      <span
                        className="font-mono-num"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        第 {detailPage} 页
                      </span>
                      <button
                        type="button"
                        disabled={!detailData?.has_more}
                        onClick={() => setDetailPage((p) => p + 1)}
                        className="rounded border px-3 py-1 disabled:opacity-40"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        下一页
                      </button>
                    </div>
                  )}
                </div>
              )}
            </div>
          ) : activeTab === 'top_lists' ? (
            /* Top Lists Grid */
            topListsLoading ? (
              <div className="flex items-center justify-center py-12 text-xs text-[var(--text-muted)]">
                <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                正在加载排行榜…
              </div>
            ) : topListsError ? (
              <div
                className="rounded-xl border p-4 text-xs"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'rgba(239, 68, 68, 0.35)',
                  color: '#dc2626',
                }}
              >
                读取排行榜失败：{getErrorMessage(topListsErrObj)}
              </div>
            ) : (topListsData?.groups?.length ?? 0) === 0 ? (
              <div
                className="rounded-xl border border-dashed p-8 text-center text-xs"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                当前插件暂未返回排行榜数据，可切换「推荐歌单」或其它发现源。
              </div>
            ) : (
              <div className="space-y-6">
                {(topListsData?.groups ?? []).map((group) => (
                  <div key={group.title} className="space-y-2.5">
                    <h3 className="text-sm font-semibold">{group.title}</h3>
                    <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
                      {(group.items ?? []).map((item) => (
                        <button
                          key={item.id}
                          type="button"
                          onClick={() => {
                            setDetailPage(1)
                            setDetailTarget({
                              kind: 'top_list',
                              id: item.id,
                              fallbackTitle: item.title,
                              fallbackCover: item.cover_url,
                              fallbackDescription: item.description,
                            })
                          }}
                          className="group flex flex-col overflow-hidden rounded-xl border text-left transition hover:-translate-y-0.5 hover:shadow-md"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        >
                          <div className="relative aspect-square w-full overflow-hidden">
                            <DiscoverCover
                              pluginId={activePluginId}
                              coverUrl={item.cover_url}
                              alt={item.title}
                              className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
                            />
                            {item.update_frequency && (
                              <span className="absolute right-1.5 bottom-1.5 rounded bg-black/65 px-1.5 py-0.5 text-[10px] text-white">
                                {item.update_frequency}
                              </span>
                            )}
                          </div>
                          <div className="p-2.5">
                            <div className="truncate text-xs font-medium">
                              {item.title}
                            </div>
                            {item.description && (
                              <div
                                className="mt-0.5 line-clamp-2 text-[11px]"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {item.description}
                              </div>
                            )}
                          </div>
                        </button>
                      ))}
                    </div>
                  </div>
                ))}
              </div>
            )
          ) : (
            /* Recommend Sheets */
            <div className="space-y-4">
              {/* Tag Filter Bar */}
              <div className="space-y-2">
                <div className="flex flex-wrap items-center gap-1.5">
                  <button
                    type="button"
                    onClick={() => {
                      setSelectedTag('')
                      setSheetsPage(1)
                    }}
                    className="rounded-full border px-2.5 py-1 text-xs transition"
                    style={{
                      background:
                        selectedTag === ''
                          ? 'var(--accent-soft)'
                          : 'var(--bg-surface)',
                      borderColor:
                        selectedTag === ''
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                      color:
                        selectedTag === ''
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                    }}
                  >
                    全部推荐
                  </button>
                  {(tagsData?.pinned ?? []).map((tag) => {
                    const active = selectedTag === tag.id
                    return (
                      <button
                        key={tag.id}
                        type="button"
                        onClick={() => {
                          setSelectedTag(tag.id)
                          setSheetsPage(1)
                        }}
                        className="rounded-full border px-2.5 py-1 text-xs transition"
                        style={{
                          background: active
                            ? 'var(--accent-soft)'
                            : 'var(--bg-surface)',
                          borderColor: active
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                          color: active
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        {tag.name}
                      </button>
                    )
                  })}
                  {(tagsData?.groups?.length ?? 0) > 0 && (
                    <button
                      type="button"
                      onClick={() => setTagsExpanded((v) => !v)}
                      className="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs hover:bg-[var(--bg-hover)]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-muted)',
                      }}
                    >
                      <Tag className="h-3 w-3" />
                      <span>{tagsExpanded ? '收起分类' : '更多分类'}</span>
                    </button>
                  )}
                </div>

                {tagsExpanded && (tagsData?.groups?.length ?? 0) > 0 && (
                  <div
                    className="space-y-2 rounded-xl border p-3 text-xs"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    {(tagsData?.groups ?? []).map((group) => (
                      <div
                        key={group.title}
                        className="flex flex-wrap items-center gap-1.5"
                      >
                        <span
                          className="w-14 shrink-0 font-medium"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {group.title}
                        </span>
                        {(group.tags ?? []).map((tag) => {
                          const active = selectedTag === tag.id
                          return (
                            <button
                              key={`${group.title}-${tag.id}`}
                              type="button"
                              onClick={() => {
                                setSelectedTag(tag.id)
                                setSheetsPage(1)
                                setTagsExpanded(false)
                              }}
                              className="rounded px-2 py-0.5 text-[11px] hover:bg-[var(--bg-hover)]"
                              style={{
                                background: active
                                  ? 'var(--accent-soft)'
                                  : 'transparent',
                                color: active
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              {tag.name}
                            </button>
                          )
                        })}
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {sheetsLoading ? (
                <div className="flex items-center justify-center py-12 text-xs text-[var(--text-muted)]">
                  <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                  正在加载推荐歌单…
                </div>
              ) : sheetsError ? (
                <div
                  className="rounded-xl border p-4 text-xs"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'rgba(239, 68, 68, 0.35)',
                    color: '#dc2626',
                  }}
                >
                  加载推荐歌单失败：{getErrorMessage(sheetsErrObj)}
                </div>
              ) : (sheetsData?.sheets?.length ?? 0) === 0 ? (
                <div
                  className="rounded-xl border border-dashed p-8 text-center text-xs"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  该分类下暂无推荐歌单。
                </div>
              ) : (
                <>
                  <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
                    {(sheetsData?.sheets ?? []).map((sheet) => (
                      <button
                        key={sheet.id}
                        type="button"
                        onClick={() => {
                          setDetailPage(1)
                          setDetailTarget({
                            kind: 'sheet',
                            id: sheet.id,
                            fallbackTitle: sheet.title,
                            fallbackCover: sheet.cover_url,
                            fallbackDescription: sheet.description,
                          })
                        }}
                        className="group flex flex-col overflow-hidden rounded-xl border text-left transition hover:-translate-y-0.5 hover:shadow-md"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        <div className="relative aspect-square w-full overflow-hidden">
                          <DiscoverCover
                            pluginId={activePluginId}
                            coverUrl={sheet.cover_url}
                            alt={sheet.title}
                            className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
                          />
                          {formatPlayCount(sheet.play_count) && (
                            <span className="font-mono-num absolute top-1.5 right-1.5 rounded bg-black/65 px-1.5 py-0.5 text-[10px] text-white">
                              ▶ {formatPlayCount(sheet.play_count)}
                            </span>
                          )}
                        </div>
                        <div className="p-2.5">
                          <div className="line-clamp-2 text-xs font-medium">
                            {sheet.title}
                          </div>
                          {sheet.artist && (
                            <div
                              className="mt-1 truncate text-[11px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {sheet.artist}
                            </div>
                          )}
                        </div>
                      </button>
                    ))}
                  </div>

                  {(sheetsPage > 1 || sheetsData?.has_more) && (
                    <div className="flex items-center justify-center gap-3 pt-2 text-xs">
                      <button
                        type="button"
                        disabled={sheetsPage <= 1}
                        onClick={() => setSheetsPage((p) => Math.max(1, p - 1))}
                        className="rounded-md border px-3 py-1 disabled:opacity-40"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        上一页
                      </button>
                      <span
                        className="font-mono-num"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        第 {sheetsPage} 页
                      </span>
                      <button
                        type="button"
                        disabled={!sheetsData?.has_more}
                        onClick={() => setSheetsPage((p) => p + 1)}
                        className="rounded-md border px-3 py-1 disabled:opacity-40"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        下一页
                      </button>
                    </div>
                  )}
                </>
              )}
            </div>
          )}
        </div>
      </div>
    </section>
  )
}
