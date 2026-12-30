import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import {
  AudioWaveform,
  Disc3,
  Fingerprint,
  FolderPlus,
  FolderSync,
  Heart,
  ListMusic,
  MessageSquareQuote,
  RefreshCw,
  Search,
  Sparkles,
  UserRound,
} from 'lucide-react'
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema.d.ts'
import { MotionTabIndicator } from '../../components/MotionPrimitives'
import { usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import type { LibraryMaintenanceTab } from './LibraryMaintenanceModal'
import { buildEffectiveSearchQuery } from './recognizeUtils'
import type { TagEditTarget } from './TagEditorDrawer'
import {
  TrackGroupBar,
  TrackSortBar,
  TrackTable,
  type TrackTableRow,
  trackRowToPlayable,
} from './TrackTable'
import {
  buildGroupedTrackRows,
  loadTrackGroupMode,
  saveTrackGroupMode,
  type TrackGroupMode,
} from './trackGrouping'
import { useViewSortPreference } from './useViewSortPreference'

const LazyAudioRecognizeModal = lazy(() =>
  import('./AudioRecognizeModal').then((m) => ({
    default: m.AudioRecognizeModal,
  })),
)

const LazyAlbumsView = lazy(() =>
  import('./AlbumsView').then((m) => ({ default: m.AlbumsView })),
)
const LazyArtistsView = lazy(() =>
  import('./ArtistsView').then((m) => ({ default: m.ArtistsView })),
)
const LazyLibraryMaintenanceModal = lazy(() =>
  import('./LibraryMaintenanceModal').then((m) => ({
    default: m.LibraryMaintenanceModal,
  })),
)
const LazySmartPlaylistBuilderModal = lazy(() =>
  import('./SmartPlaylistBuilderModal').then((m) => ({
    default: m.SmartPlaylistBuilderModal,
  })),
)

type LibraryBrowseDimension = 'songs' | 'artists' | 'albums'

const MAX_AUTO_GROUP_LOAD = 3000

interface LibraryViewProps {
  /** 视图预设：`'all'` 为全部歌曲，`'favorites'` 为「我喜欢的音乐」快捷视图。 */
  preset?: 'all' | 'favorites'
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

const MIN_RATING_OPTIONS = [
  { value: 0, label: '全部评分' },
  { value: 6, label: '≥ 3.0★' },
  { value: 7, label: '≥ 3.5★' },
  { value: 8, label: '≥ 4.0★' },
  { value: 9, label: '≥ 4.5★' },
  { value: 10, label: '仅 5.0★' },
]

/**
 * 高密度曲库工作台：统一 `TrackTable` 虚拟滚动 + 可点击排序表头（后端记忆）+ FTS5 检索 + 喜欢/半星评分过滤 + 扫描导入。
 *
 * # 参数
 * - `preset`：视图预设（`'all'` / `'favorites'`）
 * - `onEditTags`：打开「编辑歌曲信息」抽屉回调
 * - `onNotify`：轻量 Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LibraryView({
  preset = 'all',
  onEditTags,
  onInspectSong,
  onNotify,
}: LibraryViewProps) {
  const [searchText, setSearchText] = useState('')
  const [lyricsSearchMode, setLyricsSearchMode] = useState(false)
  const [recognizeOpen, setRecognizeOpen] = useState(false)
  const [smartBuilderOpen, setSmartBuilderOpen] = useState(false)
  const [lyricsOnly, setLyricsOnly] = useState(false)
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const [minRating, setMinRating] = useState(0)
  const [maintenanceTab, setMaintenanceTab] =
    useState<LibraryMaintenanceTab | null>(null)
  const [dimension, setDimension] = useState<LibraryBrowseDimension>('songs')

  // 轻量订阅后台扫描与指纹计算状态：仅运行中按秒刷新，关闭弹窗后在顶栏按钮展示实时进度微徽章
  const { data: scanStatus } = useQuery({
    queryKey: ['library-scan-status'],
    enabled: preset === 'all',
    staleTime: 15_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/scan/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1500 : false),
  })

  const { data: fpStatus } = useQuery({
    queryKey: ['library-fingerprint-status'],
    enabled: preset === 'all',
    staleTime: 30_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/fingerprints/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1500 : false),
  })
  const [selectedAlbumId, setSelectedAlbumId] = useState<number | null>(null)
  const [groupMode, setGroupMode] = useState<TrackGroupMode>(() =>
    preset === 'favorites' ? loadTrackGroupMode('favorites') : 'flat',
  )
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(
    () => new Set(),
  )

  useEffect(() => {
    if (preset === 'favorites') {
      setDimension('songs')
      setSelectedAlbumId(null)
      setGroupMode(loadTrackGroupMode('favorites'))
      setCollapsedGroups(new Set())
    } else {
      setGroupMode('flat')
      setCollapsedGroups(new Set())
    }
  }, [preset])

  const handleChangeGroupMode = useCallback((next: TrackGroupMode) => {
    setGroupMode(next)
    setCollapsedGroups(new Set())
    saveTrackGroupMode('favorites', next)
  }, [])

  const handleToggleGroupCollapse = useCallback((groupKey: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (next.has(groupKey)) next.delete(groupKey)
      else next.add(groupKey)
      return next
    })
  }, [])

  const viewKey = preset === 'favorites' ? 'favorites' : 'library'
  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference(viewKey, 'added_at', 'desc')

  const playFromList = usePlayerStore((s) => s.playFromList)

  const trimmedQuery = searchText.trim()
  const effectiveSearchQuery = useMemo(
    () => buildEffectiveSearchQuery(trimmedQuery, lyricsSearchMode),
    [trimmedQuery, lyricsSearchMode],
  )
  const effectiveFavoriteFilter = preset === 'favorites' || favoritesOnly
  const effectiveMinRating = minRating > 0 ? minRating : undefined

  const {
    data: songPages,
    fetchNextPage,
    hasNextPage,
    isFetching,
    isLoading,
    isError,
    error,
  } = useInfiniteQuery({
    queryKey: [
      'library-songs',
      effectiveSearchQuery,
      effectiveFavoriteFilter,
      effectiveMinRating ?? 0,
      sortBy,
      sortOrder,
    ],
    initialPageParam: 0,
    getNextPageParam: (page: components['schemas']['LibrarySongPage']) => {
      const next = page.offset + page.items.length
      return page.items.length && next < page.total ? next : undefined
    },
    queryFn: async ({
      pageParam,
      signal,
    }): Promise<components['schemas']['LibrarySongPage']> => {
      const api = createApiClient()
      if (effectiveSearchQuery) {
        const resp = await api.GET('/api/library/search', {
          signal,
          params: {
            query: {
              query: effectiveSearchQuery,
              limit: 500,
              offset: pageParam,
              sort_by: sortBy,
              sort_order: sortOrder,
              ...(effectiveFavoriteFilter ? { favorite: true } : {}),
              ...(effectiveMinRating !== undefined
                ? { min_rating: effectiveMinRating }
                : {}),
            },
          },
        })
        return unwrapApiData(resp)
      }
      const resp = await api.GET('/api/library/songs', {
        signal,
        params: {
          query: {
            limit: 500,
            offset: pageParam,
            sort_by: sortBy,
            sort_order: sortOrder,
            ...(effectiveFavoriteFilter ? { favorite: true } : {}),
            ...(effectiveMinRating !== undefined
              ? { min_rating: effectiveMinRating }
              : {}),
          },
        },
      })
      return unwrapApiData(resp)
    },
  })

  const visibleSongs = useMemo(() => {
    const items = songPages?.pages.flatMap((page) => page.items) ?? []
    if (!lyricsOnly) return items
    return items.filter(
      (song) => song.lyrics_source_kind && song.lyrics_source_kind !== 'none',
    )
  }, [songPages, lyricsOnly])

  const playSeq = useRef(0)
  useEffect(() => {
    return () => {
      playSeq.current++
    }
  }, [])

  const handleNearEnd = useCallback(() => {
    if (hasNextPage && !isFetching && !isError) {
      void fetchNextPage()
    }
  }, [hasNextPage, isFetching, isError, fetchNextPage])

  const activeGroupMode: TrackGroupMode =
    preset === 'favorites' ? groupMode : 'flat'

  // 「我喜欢的音乐」切入分组模式时，在安全上限内自动补齐分页以完整归组
  useEffect(() => {
    if (
      preset === 'favorites' &&
      activeGroupMode !== 'flat' &&
      hasNextPage &&
      !isFetching &&
      !isError &&
      visibleSongs.length < MAX_AUTO_GROUP_LOAD
    ) {
      void fetchNextPage()
    }
  }, [
    preset,
    activeGroupMode,
    hasNextPage,
    isFetching,
    isError,
    visibleSongs.length,
    fetchNextPage,
  ])

  const groupedPreview = useMemo(
    () => buildGroupedTrackRows(visibleSongs, activeGroupMode, collapsedGroups),
    [visibleSongs, activeGroupMode, collapsedGroups],
  )

  const allCollapsed =
    groupedPreview.groups.length > 0 &&
    groupedPreview.groups.every((g) => collapsedGroups.has(g.key))

  const handleToggleCollapseAll = useCallback(() => {
    if (allCollapsed) {
      setCollapsedGroups(new Set())
    } else {
      setCollapsedGroups(new Set(groupedPreview.groups.map((g) => g.key)))
    }
  }, [allCollapsed, groupedPreview.groups])

  const handlePlayGroup = useCallback(
    (groupSongs: TrackTableRow[], groupLabel: string) => {
      const list = groupSongs.map(trackRowToPlayable)
      if (list.length === 0) return
      playFromList(list, 0, `我喜欢的音乐 · ${groupLabel}`)
      onNotify(`开始播放分组「${groupLabel}」（${list.length} 首）`)
    },
    [playFromList, onNotify],
  )

  const handlePlayGroupedTrack = useCallback(
    (orderedSongs: TrackTableRow[], orderedIndex: number) => {
      const list = orderedSongs.map(trackRowToPlayable)
      if (list.length === 0) return
      const label = trimmedQuery ? `搜索「${trimmedQuery}」` : '我喜欢的音乐'
      playFromList(list, orderedIndex, label)
    },
    [playFromList, trimmedQuery],
  )

  // 只有明确从「全部/搜索」播放时才补齐尚未滚动到的页面，避免截短播放队列。
  const handlePlayRow = async (
    index: number,
    initialOffsetSeconds?: number,
  ) => {
    const seq = ++playSeq.current
    const target = visibleSongs[index]?.id
    let pages = songPages
    let more = hasNextPage
    while (more) {
      const result = await fetchNextPage({ cancelRefetch: false })
      if (seq !== playSeq.current) return
      if (
        result.isError ||
        !result.data ||
        result.data.pages.length <= (pages?.pages.length ?? 0)
      ) {
        onNotify('未能加载完整播放队列，请重试')
        return
      }
      pages = result.data
      more = result.hasNextPage
    }
    const songs = pages?.pages.flatMap((page) => page.items) ?? []
    const playable = songs
      .filter(
        (song) =>
          !lyricsOnly ||
          (song.lyrics_source_kind && song.lyrics_source_kind !== 'none'),
      )
      .map(trackRowToPlayable)
    const start = playable.findIndex((track) => track.id === target)
    if (start < 0) return
    const label = trimmedQuery
      ? `搜索「${trimmedQuery}」`
      : effectiveFavoriteFilter
        ? '我喜欢的音乐'
        : effectiveMinRating
          ? `精选 ≥ ${(effectiveMinRating / 2).toFixed(1)}★`
          : '全部歌曲'
    playFromList(playable, start, label, undefined, initialOffsetSeconds)
  }

  const emptyText = effectiveFavoriteFilter
    ? '还没有红心喜欢的曲目，点击曲目行或播放栏的红心图标即可收藏。'
    : minRating > 0
      ? '当前星级筛选下暂无曲目，可降低最低星级或先给曲目打分。'
      : '暂无曲目，点击上方「曲库目录与扫描」导入本地音频，或前往「插件」一键收入曲库。'

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* Sub-toolbar */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex flex-wrap items-center gap-1.5">
          {/* 「全部歌曲」顶栏三维分段器：歌曲（后端分页大表）/ 艺人（后端聚合墙）/ 专辑（虚拟专辑墙） */}
          {preset === 'all' && (
            <fieldset
              aria-label="曲库浏览维度"
              className="mr-1 inline-flex h-8 items-center rounded-md border p-0.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              {(
                [
                  ['songs', '歌曲', ListMusic],
                  ['artists', '艺人', UserRound],
                  ['albums', '专辑', Disc3],
                ] as const
              ).map(([dim, label, Icon]) => {
                const active = dimension === dim
                return (
                  <button
                    key={dim}
                    type="button"
                    aria-pressed={active}
                    onClick={() => setDimension(dim)}
                    className="relative inline-flex h-7 items-center gap-1 rounded px-2.5 text-xs font-medium transition-colors"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    {active && (
                      <MotionTabIndicator
                        layoutId="library-dimension-tab"
                        className="rounded"
                        style={{ background: 'var(--accent-soft)' }}
                      />
                    )}
                    <Icon className="relative z-10 h-3.5 w-3.5" />
                    <span className="relative z-10">{label}</span>
                  </button>
                )
              })}
            </fieldset>
          )}

          {(preset === 'favorites' || dimension === 'songs') && (
            <>
              <button
                type="button"
                onClick={() => {
                  playSeq.current++
                  setLyricsOnly(false)
                  if (preset === 'all') setFavoritesOnly(false)
                }}
                className="rounded-full border px-3 py-1 text-xs transition"
                style={{
                  background:
                    !lyricsOnly && (preset === 'favorites' || !favoritesOnly)
                      ? 'var(--bg-surface)'
                      : 'transparent',
                  borderColor:
                    !lyricsOnly && (preset === 'favorites' || !favoritesOnly)
                      ? 'var(--border-strong)'
                      : 'var(--border-subtle)',
                  color:
                    !lyricsOnly && (preset === 'favorites' || !favoritesOnly)
                      ? 'var(--text-primary)'
                      : 'var(--text-secondary)',
                  fontWeight:
                    !lyricsOnly && (preset === 'favorites' || !favoritesOnly)
                      ? 500
                      : 400,
                }}
              >
                {preset === 'favorites' ? '我喜欢的' : '全部'} (
                {songPages?.pages[0]?.total ?? visibleSongs.length})
              </button>

              {preset === 'all' && (
                <button
                  type="button"
                  onClick={() => {
                    playSeq.current++
                    setFavoritesOnly((prev) => !prev)
                  }}
                  className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs transition"
                  style={{
                    background: favoritesOnly
                      ? 'rgba(229, 72, 109, 0.1)'
                      : 'transparent',
                    borderColor: favoritesOnly
                      ? 'rgba(229, 72, 109, 0.45)'
                      : 'var(--border-subtle)',
                    color: favoritesOnly ? '#e5486d' : 'var(--text-secondary)',
                    fontWeight: favoritesOnly ? 500 : 400,
                  }}
                >
                  <Heart
                    className="h-3 w-3"
                    fill={favoritesOnly ? 'currentColor' : 'none'}
                  />
                  <span>仅喜欢</span>
                </button>
              )}

              <select
                value={minRating}
                onChange={(e) => {
                  playSeq.current++
                  setMinRating(Number(e.target.value))
                }}
                aria-label="按最低星级筛选"
                className="h-7 cursor-pointer rounded-full border px-2.5 text-xs outline-none transition hover:border-[var(--border-strong)]"
                style={{
                  background:
                    minRating > 0 ? 'var(--accent-soft)' : 'var(--bg-surface)',
                  borderColor:
                    minRating > 0
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                  color:
                    minRating > 0
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                }}
              >
                {MIN_RATING_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>

              <button
                type="button"
                onClick={() => {
                  playSeq.current++
                  setLyricsOnly((prev) => !prev)
                }}
                className="rounded-full border px-3 py-1 text-xs transition"
                style={{
                  background: lyricsOnly ? 'var(--bg-surface)' : 'transparent',
                  borderColor: lyricsOnly
                    ? 'var(--border-strong)'
                    : 'var(--border-subtle)',
                  color: lyricsOnly
                    ? 'var(--text-primary)'
                    : 'var(--text-secondary)',
                  fontWeight: lyricsOnly ? 500 : 400,
                }}
              >
                含内嵌歌词
              </button>

              {preset === 'favorites' && (
                <TrackGroupBar
                  groupMode={groupMode}
                  onChangeGroupMode={handleChangeGroupMode}
                  groupCount={groupedPreview.groups.length}
                  allCollapsed={allCollapsed}
                  onToggleCollapseAll={handleToggleCollapseAll}
                  compact
                />
              )}

              <TrackSortBar
                sortBy={sortBy}
                sortOrder={sortOrder}
                onChangeSort={(next) => {
                  playSeq.current++
                  setSort(next)
                }}
                onToggleOrder={() => {
                  playSeq.current++
                  toggleOrder()
                }}
                compact
              />
            </>
          )}

          {preset === 'all' && (
            <>
              <button
                type="button"
                onClick={() => setMaintenanceTab('roots')}
                className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs transition hover:bg-[var(--bg-hover)]"
                style={{
                  background: scanStatus?.running
                    ? 'var(--accent-soft)'
                    : 'transparent',
                  borderColor: scanStatus?.running
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: scanStatus?.running
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                {scanStatus?.running ? (
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <FolderPlus className="h-3.5 w-3.5" />
                )}
                <span>
                  {scanStatus?.running
                    ? scanStatus.job && scanStatus.job.discovered_count > 0
                      ? `扫描中 ${Math.min(100, Math.round((scanStatus.job.processed_count / scanStatus.job.discovered_count) * 100))}%`
                      : '后台扫描中…'
                    : '曲库目录与扫描'}
                </span>
              </button>

              <button
                type="button"
                onClick={() => setMaintenanceTab('duplicates')}
                className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs transition hover:bg-[var(--bg-hover)]"
                style={{
                  background: fpStatus?.running
                    ? 'var(--accent-soft)'
                    : 'transparent',
                  borderColor: fpStatus?.running
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: fpStatus?.running
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                {fpStatus?.running ? (
                  <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Fingerprint className="h-3.5 w-3.5" />
                )}
                <span>
                  {fpStatus?.running && fpStatus.job && fpStatus.job.total > 0
                    ? `指纹 ${Math.min(100, Math.round((fpStatus.job.processed / fpStatus.job.total) * 100))}%`
                    : '查重'}
                </span>
              </button>

              <button
                type="button"
                onClick={() => setMaintenanceTab('organize')}
                className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs transition hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'transparent',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <FolderSync className="h-3.5 w-3.5" />
                <span>路径整理</span>
              </button>

              <button
                type="button"
                onClick={() => setSmartBuilderOpen(true)}
                className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs font-medium transition hover:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--accent-soft)',
                  borderColor: 'var(--accent-primary)',
                  color: 'var(--accent-primary)',
                }}
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>智能拉歌</span>
              </button>
            </>
          )}
        </div>

        {(preset === 'favorites' || dimension === 'songs') && (
          <div className="flex items-center gap-1.5">
            <button
              type="button"
              onClick={() => {
                playSeq.current++
                setLyricsSearchMode((prev) => !prev)
              }}
              aria-pressed={lyricsSearchMode}
              title="开启后将普通关键词限定为只搜歌词正文（可与 artist:/tag: 组合）"
              className="inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs transition hover:border-[var(--border-strong)]"
              style={{
                background: lyricsSearchMode
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                borderColor: lyricsSearchMode
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: lyricsSearchMode
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
                fontWeight: lyricsSearchMode ? 500 : 400,
              }}
            >
              <MessageSquareQuote className="h-3.5 w-3.5" />
              <span>搜歌词</span>
            </button>
            <div className="relative flex items-center">
              <Search
                className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
                style={{ color: 'var(--text-muted)' }}
              />
              <input
                type="search"
                value={searchText}
                onChange={(e) => {
                  playSeq.current++
                  setSearchText(e.target.value)
                }}
                placeholder={
                  lyricsSearchMode
                    ? '输入歌词片段（可叠加 artist:/tag:）…'
                    : '搜索曲目、艺人、lyrics:歌词…'
                }
                className="h-8 w-52 rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)] lg:w-60"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: lyricsSearchMode
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
            <button
              type="button"
              onClick={() => setRecognizeOpen(true)}
              title="离线听歌识曲（麦克风 / 系统声音 / 上传音频片段）"
              aria-label="离线听歌识曲"
              className="inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium transition hover:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <AudioWaveform
                className="h-3.5 w-3.5"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span className="hidden sm:inline">识曲</span>
            </button>
          </div>
        )}
      </div>

      {/* 本地曲库离线听歌识曲居中弹窗 */}
      {recognizeOpen && (
        <Suspense fallback={null}>
          <LazyAudioRecognizeModal
            open
            onClose={() => setRecognizeOpen(false)}
            onNotify={onNotify}
            onOpenIndexPanel={() => setMaintenanceTab('duplicates')}
          />
        </Suspense>
      )}

      {/* 居中宽模态弹窗承载「目录与扫描」与「声学指纹与查重」，彻底避免曲目列表位移 */}
      {maintenanceTab != null && (
        <Suspense fallback={null}>
          <LazyLibraryMaintenanceModal
            open
            initialTab={maintenanceTab}
            onClose={() => setMaintenanceTab(null)}
            onNotify={onNotify}
          />
        </Suspense>
      )}

      {/* v2 精修版智能拉歌单 & 条件构造器弹窗 */}
      {smartBuilderOpen && (
        <Suspense fallback={null}>
          <LazySmartPlaylistBuilderModal
            open
            initialQuery={searchText}
            onClose={() => setSmartBuilderOpen(false)}
            onNotify={onNotify}
            onOpenTagManager={() => {
              setSmartBuilderOpen(false)
              setMaintenanceTab('tags')
            }}
          />
        </Suspense>
      )}

      {/* 主体：全部歌曲支持 歌曲 / 艺人 / 专辑 三维切换；我喜欢的音乐支持虚拟折叠分组 */}
      {preset === 'all' && dimension === 'artists' ? (
        <Suspense
          fallback={
            <div
              className="flex flex-1 items-center justify-center text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              正在加载艺人视图…
            </div>
          }
        >
          <LazyArtistsView
            onEditTags={onEditTags}
            onInspectSong={onInspectSong}
            onNotify={onNotify}
          />
        </Suspense>
      ) : preset === 'all' && dimension === 'albums' ? (
        <Suspense
          fallback={
            <div
              className="flex flex-1 items-center justify-center text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              正在加载专辑视图…
            </div>
          }
        >
          <LazyAlbumsView
            selectedAlbumId={selectedAlbumId}
            onSelectAlbum={setSelectedAlbumId}
            onEditTags={onEditTags}
            onInspectSong={onInspectSong}
            onNotify={onNotify}
          />
        </Suspense>
      ) : (
        <TrackTable
          songs={visibleSongs}
          sortBy={sortBy}
          sortOrder={sortOrder}
          onToggleColumnSort={(col) => {
            playSeq.current++
            toggleColumnSort(col)
          }}
          onPlayRow={(idx) => void handlePlayRow(idx)}
          onPlayRowAtOffset={(idx, offset) => void handlePlayRow(idx, offset)}
          groupMode={activeGroupMode}
          collapsedGroups={collapsedGroups}
          onToggleGroupCollapse={handleToggleGroupCollapse}
          onPlayGroup={handlePlayGroup}
          onPlayGroupedTrack={handlePlayGroupedTrack}
          onEditTags={onEditTags}
          onInspectSong={onInspectSong}
          onNotify={onNotify}
          isLoading={isLoading}
          loadingText="正在加载曲库索引…"
          errorText={
            isError
              ? `无法连接 Melo daemon（${error instanceof Error ? error.message : '网络错误'}），请在「设置」检查地址或 Bearer Token。`
              : null
          }
          emptyText={emptyText}
          onNearEnd={handleNearEnd}
          footerHint={
            isFetching && !isLoading
              ? '正在加载更多曲目…'
              : preset === 'favorites' &&
                  activeGroupMode !== 'flat' &&
                  hasNextPage
                ? `当前已按前 ${visibleSongs.length} 首分组，继续下滑可加载更多`
                : null
          }
        />
      )}
    </section>
  )
}
