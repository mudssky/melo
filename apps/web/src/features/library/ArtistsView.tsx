import { useQuery } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  ArrowLeft,
  Disc3,
  LayoutGrid,
  LayoutList,
  Play,
  Search,
  UserRound,
  X,
} from 'lucide-react'
import {
  memo,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { MotionTabIndicator } from '../../components/MotionPrimitives'
import { coverFallbackGradient } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { formatPlaylistUpdatedDate } from './playlistWallLayout'
import type { TagEditTarget } from './TagEditorDrawer'
import {
  TrackGroupBar,
  TrackSortBar,
  TrackTable,
  type TrackTableRow,
  trackRowToPlayable,
} from './TrackTable'
import {
  ARTIST_WALL_SORT_STORAGE_KEY,
  ARTIST_WALL_VIEW_STORAGE_KEY,
  type ArtistItem,
  type ArtistWallSort,
  type ArtistWallViewMode,
  buildGroupedTrackRows,
  computeArtistGridMetrics,
  filterAndSortArtists,
  loadTrackGroupMode,
  parseArtistWallSort,
  parseArtistWallViewMode,
  saveTrackGroupMode,
  type TrackGroupMode,
} from './trackGrouping'
import { sortTrackItems, useViewSortPreference } from './useViewSortPreference'

const VIEW_MODE_OPTIONS: readonly {
  id: ArtistWallViewMode
  label: string
  hint: string
  icon: typeof LayoutGrid
}[] = [
  {
    id: 'grid',
    label: '圆形封面墙',
    hint: '圆形封面卡片墙（默认）',
    icon: LayoutGrid,
  },
  {
    id: 'list',
    label: '紧凑列表',
    hint: '紧凑列表视图',
    icon: LayoutList,
  },
]

interface ArtistAvatarProps {
  coverSongId?: number | null
  name: string
  sizeClass?: string
  compact?: boolean
}

/** 艺人圆形头像组件（异步懒加载 + 平滑淡入 + 渐变首字/图标占位）。 */
const ArtistAvatar = memo(function ArtistAvatar({
  coverSongId,
  name,
  sizeClass = 'h-full w-full',
  compact = false,
}: ArtistAvatarProps) {
  const src =
    coverSongId != null ? buildSongArtworkUrl(coverSongId, 'thumb') : null
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null)

  const hasImage = src != null && failedSrc !== src
  const isLoaded = src != null && loadedSrc === src

  return (
    <div
      className={`relative flex items-center justify-center overflow-hidden rounded-full text-white ${sizeClass}`}
      style={{ background: coverFallbackGradient(name) }}
    >
      {hasImage ? (
        <>
          {!isLoaded && (
            <UserRound
              className={`pointer-events-none absolute opacity-55 ${
                compact ? 'h-4 w-4' : 'h-8 w-8'
              }`}
            />
          )}
          <img
            src={src}
            alt={name}
            loading="lazy"
            decoding="async"
            onLoad={() => setLoadedSrc(src)}
            onError={() => setFailedSrc(src)}
            className={`h-full w-full object-cover transition-opacity duration-200 ${
              isLoaded ? 'opacity-100' : 'opacity-0'
            }`}
          />
        </>
      ) : (
        <UserRound
          className={`opacity-85 ${compact ? 'h-4 w-4' : 'h-9 w-9 stroke-[1.5]'}`}
        />
      )}
    </div>
  )
})

interface ArtistDetailViewProps {
  artistId: number
  onBack: () => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

function ArtistDetailView({
  artistId,
  onBack,
  onEditTags,
  onInspectSong,
  onNotify,
}: ArtistDetailViewProps) {
  const playFromList = usePlayerStore((s) => s.playFromList)
  const [selectedAlbumTitle, setSelectedAlbumTitle] = useState<string | null>(
    null,
  )
  const viewKey = `artist:${artistId}`
  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference(viewKey, 'default', 'asc')

  const [groupMode, setGroupMode] = useState<TrackGroupMode>(() => {
    const saved = loadTrackGroupMode(viewKey)
    return saved === 'artist' ? 'flat' : saved
  })
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(
    () => new Set(),
  )

  const handleChangeGroupMode = useCallback(
    (next: TrackGroupMode) => {
      setGroupMode(next)
      setCollapsedGroups(new Set())
      saveTrackGroupMode(viewKey, next)
    },
    [viewKey],
  )

  const { data, isLoading, error } = useQuery({
    queryKey: ['library-artist-detail', artistId],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/artists/{id}', {
        params: { path: { id: artistId } },
      })
      return unwrapApiData(resp)
    },
  })

  const filteredAndSortedSongs = useMemo(() => {
    const raw = data?.songs ?? []
    const scoped = selectedAlbumTitle
      ? raw.filter((s) => (s.album ?? '') === selectedAlbumTitle)
      : raw
    return sortTrackItems(scoped, sortBy, sortOrder)
  }, [data?.songs, selectedAlbumTitle, sortBy, sortOrder])

  const effectiveGroupMode: TrackGroupMode = selectedAlbumTitle
    ? 'flat'
    : groupMode

  const groupPreview = useMemo(
    () =>
      buildGroupedTrackRows(
        filteredAndSortedSongs,
        effectiveGroupMode,
        collapsedGroups,
      ),
    [filteredAndSortedSongs, effectiveGroupMode, collapsedGroups],
  )

  const allCollapsed =
    groupPreview.groups.length > 0 &&
    groupPreview.groups.every((g) => collapsedGroups.has(g.key))

  const handleToggleCollapseAll = useCallback(() => {
    if (allCollapsed) {
      setCollapsedGroups(new Set())
    } else {
      setCollapsedGroups(new Set(groupPreview.groups.map((g) => g.key)))
    }
  }, [allCollapsed, groupPreview.groups])

  const handleToggleGroupCollapse = useCallback((groupKey: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (next.has(groupKey)) next.delete(groupKey)
      else next.add(groupKey)
      return next
    })
  }, [])

  const handlePlayAll = useCallback(
    (startIndex = 0) => {
      const source =
        effectiveGroupMode === 'flat'
          ? filteredAndSortedSongs
          : groupPreview.orderedSongs
      const list = source.map(trackRowToPlayable)
      if (list.length === 0) return
      const label = selectedAlbumTitle
        ? `${data?.name ?? '艺人'} · ${selectedAlbumTitle}`
        : `艺人 · ${data?.name ?? ''}`
      playFromList(list, startIndex, label)
    },
    [
      effectiveGroupMode,
      filteredAndSortedSongs,
      groupPreview.orderedSongs,
      selectedAlbumTitle,
      data?.name,
      playFromList,
    ],
  )

  const handlePlayGroupedTrack = useCallback(
    (orderedSongs: TrackTableRow[], orderedIndex: number) => {
      const list = orderedSongs.map(trackRowToPlayable)
      if (list.length === 0) return
      playFromList(list, orderedIndex, `艺人 · ${data?.name ?? ''}`)
    },
    [data?.name, playFromList],
  )

  const handlePlayGroup = useCallback(
    (groupSongs: TrackTableRow[], groupLabel: string) => {
      const list = groupSongs.map(trackRowToPlayable)
      if (list.length === 0) return
      playFromList(list, 0, `${data?.name ?? '艺人'} · ${groupLabel}`)
      onNotify(`开始播放分组「${groupLabel}」（${list.length} 首）`)
    },
    [data?.name, playFromList, onNotify],
  )

  return (
    <section className="melo-view-enter flex flex-1 flex-col overflow-hidden">
      {/* 顶部返回栏与艺人头 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b px-4 py-3"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex min-w-0 items-center gap-3">
          <button
            type="button"
            onClick={onBack}
            className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>返回艺人</span>
          </button>

          <ArtistAvatar
            coverSongId={data?.cover_song_id}
            name={data?.name ?? '艺人'}
            sizeClass="h-11 w-11 shrink-0"
            compact
          />

          <div className="min-w-0">
            <h2 className="truncate text-sm font-semibold">
              {data?.name ?? '加载中…'}
            </h2>
            <div
              className="font-mono-num mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              {data ? `${data.song_count} 首 · ${data.album_count} 张专辑` : ''}
            </div>
          </div>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {!selectedAlbumTitle && (
            <TrackGroupBar
              groupMode={groupMode}
              onChangeGroupMode={handleChangeGroupMode}
              allowedModes={['flat', 'album']}
              groupCount={groupPreview.groups.length}
              allCollapsed={allCollapsed}
              onToggleCollapseAll={handleToggleCollapseAll}
              compact
            />
          )}
          <TrackSortBar
            sortBy={sortBy}
            sortOrder={sortOrder}
            onChangeSort={setSort}
            onToggleOrder={toggleOrder}
            compact
          />
          <button
            type="button"
            disabled={filteredAndSortedSongs.length === 0}
            onClick={() => handlePlayAll(0)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            <span>播放全部</span>
          </button>
        </div>
      </div>

      {/* 该艺人的专辑横向条（点击筛选该专辑曲目，再次点击恢复全部） */}
      {data && data.albums.length > 0 && (
        <div
          className="shrink-0 border-b px-4 py-2.5"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
          }}
        >
          <div className="mb-1.5 flex items-center justify-between text-[11px]">
            <span style={{ color: 'var(--text-muted)' }}>
              专辑（{data.albums.length}）
              {selectedAlbumTitle ? ` · 当前筛选「${selectedAlbumTitle}」` : ''}
            </span>
            {selectedAlbumTitle && (
              <button
                type="button"
                onClick={() => setSelectedAlbumTitle(null)}
                className="hover:underline"
                style={{ color: 'var(--accent-primary)' }}
              >
                显示全部专辑曲目
              </button>
            )}
          </div>
          <div className="flex gap-2 overflow-x-auto pb-1">
            {data.albums.map((alb) => {
              const active = selectedAlbumTitle === alb.title
              return (
                <button
                  key={alb.id}
                  type="button"
                  onClick={() =>
                    setSelectedAlbumTitle((prev) =>
                      prev === alb.title ? null : alb.title,
                    )
                  }
                  className="melo-pressable flex w-44 shrink-0 items-center gap-2 rounded-lg border p-1.5 text-left transition hover:border-[var(--border-strong)]"
                  style={{
                    background: active
                      ? 'var(--accent-soft)'
                      : 'var(--bg-surface)',
                    borderColor: active
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                  }}
                >
                  <div
                    className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-md"
                    style={{ background: 'var(--bg-elevated)' }}
                  >
                    {alb.cover_song_id != null ? (
                      <img
                        src={buildSongArtworkUrl(alb.cover_song_id, 'thumb')}
                        alt={alb.title}
                        loading="lazy"
                        decoding="async"
                        className="h-full w-full object-cover"
                      />
                    ) : (
                      <Disc3 className="h-4 w-4 opacity-50" />
                    )}
                  </div>
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium">
                      {alb.title}
                    </div>
                    <div
                      className="font-mono-num text-[10.5px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {alb.song_count} 首{alb.year ? ` · ${alb.year}` : ''}
                    </div>
                  </div>
                </button>
              )
            })}
          </div>
        </div>
      )}

      {/* 艺人全部曲目列表（复用 TrackTable，支持平铺 / 按专辑折叠分组） */}
      <TrackTable
        songs={filteredAndSortedSongs}
        sortBy={sortBy}
        sortOrder={sortOrder}
        onToggleColumnSort={toggleColumnSort}
        onPlayRow={handlePlayAll}
        groupMode={effectiveGroupMode}
        collapsedGroups={collapsedGroups}
        onToggleGroupCollapse={handleToggleGroupCollapse}
        onPlayGroup={handlePlayGroup}
        onPlayGroupedTrack={handlePlayGroupedTrack}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
        isLoading={isLoading}
        loadingText="正在加载艺人曲目…"
        errorText={
          error
            ? `加载艺人失败：${error instanceof Error ? error.message : String(error)}`
            : null
        }
        emptyText="该艺人当前暂无曲目"
      />
    </section>
  )
}

export interface ArtistsViewProps {
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 全曲库艺人浏览视图（基于后端聚合 `GET /api/library/artists`）：
 * - 支持「圆形封面卡片墙（默认）」与「紧凑列表」双视图切换并持久化偏好；
 * - 顶栏支持实时搜索与 4 维度排序（曲目最多 / 专辑最多 / 最近加入 / 名称）；
 * - 全视图接入 `@tanstack/react-virtual` 虚拟滚动，点击进入单艺人详情页。
 *
 * # 参数
 * - `onEditTags`：打开「编辑歌曲信息」抽屉回调
 * - `onInspectSong`：查看单曲听歌足迹回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ArtistsView({
  onEditTags,
  onInspectSong,
  onNotify,
}: ArtistsViewProps) {
  const playFromList = usePlayerStore((s) => s.playFromList)
  const scrollRef = useRef<HTMLDivElement | null>(null)
  const [selectedArtistId, setSelectedArtistId] = useState<number | null>(null)
  const [searchInput, setSearchInput] = useState('')
  const deferredSearch = useDeferredValue(searchInput)
  const [viewMode, setViewMode] = useState<ArtistWallViewMode>(() =>
    parseArtistWallViewMode(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(ARTIST_WALL_VIEW_STORAGE_KEY)
        : null,
    ),
  )
  const [sort, setSort] = useState<ArtistWallSort>(() =>
    parseArtistWallSort(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(ARTIST_WALL_SORT_STORAGE_KEY)
        : null,
    ),
  )
  const [containerWidth, setContainerWidth] = useState(960)

  const handleSelectViewMode = useCallback((next: ArtistWallViewMode) => {
    setViewMode(next)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ARTIST_WALL_VIEW_STORAGE_KEY, next)
    }
  }, [])

  const handleSelectSort = useCallback((next: ArtistWallSort) => {
    setSort(next)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ARTIST_WALL_SORT_STORAGE_KEY, next)
    }
  }, [])

  useEffect(() => {
    if (selectedArtistId != null) return
    const el = scrollRef.current
    if (!el) return
    const measure = () => {
      const style = window.getComputedStyle(el)
      const padX =
        Number.parseFloat(style.paddingLeft || '0') +
        Number.parseFloat(style.paddingRight || '0')
      const next = Math.max(260, Math.floor(el.clientWidth - padX))
      if (next > 0) setContainerWidth(next)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [selectedArtistId])

  const { data: artists = [], isLoading } = useQuery({
    queryKey: ['library-artists'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/artists')
      return unwrapApiData(resp)
    },
  })

  const visibleArtists = useMemo(
    () => filterAndSortArtists(artists, deferredSearch, sort),
    [artists, deferredSearch, sort],
  )

  const metrics = useMemo(
    () => computeArtistGridMetrics(containerWidth, viewMode),
    [containerWidth, viewMode],
  )

  const rowCount = useMemo(
    () =>
      viewMode === 'list'
        ? visibleArtists.length
        : Math.ceil(visibleArtists.length / metrics.columns),
    [visibleArtists.length, viewMode, metrics.columns],
  )

  const rowVirtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => metrics.rowHeight,
    overscan: 5,
  })

  useEffect(() => {
    if (metrics.rowHeight > 0 && viewMode) {
      rowVirtualizer.measure()
    }
  }, [metrics.rowHeight, viewMode, rowVirtualizer])

  const handlePlayArtist = useCallback(
    async (artist: ArtistItem) => {
      try {
        const api = createApiClient()
        const resp = await api.GET('/api/library/artists/{id}', {
          params: { path: { id: artist.id } },
        })
        const detail = unwrapApiData(resp)
        const list = detail.songs.map(trackRowToPlayable)
        if (list.length === 0) {
          onNotify(`艺人「${artist.name}」当前暂无可播曲目`)
          return
        }
        playFromList(list, 0, `艺人 · ${artist.name}`)
        onNotify(`开始播放「${artist.name}」（${list.length} 首）`)
      } catch (err) {
        onNotify(
          `播放艺人失败：${err instanceof Error ? err.message : String(err)}`,
        )
      }
    },
    [onNotify, playFromList],
  )

  if (selectedArtistId != null) {
    return (
      <ArtistDetailView
        artistId={selectedArtistId}
        onBack={() => setSelectedArtistId(null)}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
      />
    )
  }

  const virtualRows = rowVirtualizer.getVirtualItems()

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 艺人工具栏 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div
          className="font-mono-num text-xs"
          style={{ color: 'var(--text-secondary)' }}
        >
          共 {visibleArtists.length} 位艺人
          {visibleArtists.length !== artists.length
            ? `（总计 ${artists.length}）`
            : ''}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <div className="relative">
            <Search
              className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 opacity-60"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="search"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder="搜索艺人…"
              aria-label="搜索艺人"
              className="h-8 w-44 rounded-md border pr-6 pl-8 text-xs outline-none transition focus:w-56 focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            {searchInput && (
              <button
                type="button"
                aria-label="清空艺人搜索"
                onClick={() => setSearchInput('')}
                className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>

          <select
            aria-label="艺人排序方式"
            value={sort}
            onChange={(e) => handleSelectSort(e.target.value as ArtistWallSort)}
            className="h-8 rounded-md border px-2 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <option value="songs">曲目最多</option>
            <option value="albums">专辑最多</option>
            <option value="recent">最近加入</option>
            <option value="name">按名称</option>
          </select>

          <fieldset
            aria-label="艺人展示视图"
            className="inline-flex h-8 items-center rounded-md border p-0.5"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {VIEW_MODE_OPTIONS.map((opt) => {
              const Icon = opt.icon
              const active = viewMode === opt.id
              return (
                <button
                  key={opt.id}
                  type="button"
                  title={opt.hint}
                  aria-label={opt.label}
                  aria-pressed={active}
                  onClick={() => handleSelectViewMode(opt.id)}
                  className="relative inline-flex h-7 items-center rounded px-2 text-xs transition-colors"
                  style={{
                    color: active
                      ? 'var(--accent-primary)'
                      : 'var(--text-muted)',
                  }}
                >
                  {active && (
                    <MotionTabIndicator
                      layoutId="artist-wall-view-mode"
                      className="rounded"
                      style={{ background: 'var(--accent-soft)' }}
                    />
                  )}
                  <Icon className="relative z-10 h-3.5 w-3.5" />
                </button>
              )
            })}
          </fieldset>
        </div>
      </div>

      {/* 虚拟滚动主体 */}
      <div ref={scrollRef} className="flex-1 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载艺人列表…
          </div>
        ) : visibleArtists.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            {searchInput.trim()
              ? `没有匹配「${searchInput.trim()}」的艺人`
              : '曲库中暂无艺人数据'}
          </div>
        ) : (
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              width: '100%',
              position: 'relative',
            }}
          >
            {virtualRows.map((virtualRow) => {
              if (viewMode === 'list') {
                const artist = visibleArtists[virtualRow.index]
                if (!artist) return null
                return (
                  <div
                    key={artist.id}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      height: `${metrics.rowHeight - metrics.gap}px`,
                      transform: `translateY(${virtualRow.start}px)`,
                    }}
                  >
                    <div
                      className="group flex h-full items-center justify-between gap-3 rounded-[10px] border px-3 transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]/45"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <button
                        type="button"
                        onClick={() => setSelectedArtistId(artist.id)}
                        className="flex min-w-0 flex-1 items-center gap-3 text-left"
                      >
                        <ArtistAvatar
                          coverSongId={artist.cover_song_id}
                          name={artist.name}
                          sizeClass="h-10 w-10 shrink-0"
                          compact
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-[13px] font-semibold">
                            {artist.name}
                          </div>
                          <div
                            className="font-mono-num text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {artist.song_count} 首 · {artist.album_count} 张专辑
                          </div>
                        </div>
                      </button>

                      <div className="flex shrink-0 items-center gap-3">
                        <span
                          className="font-mono-num hidden text-[11px] sm:inline"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {formatPlaylistUpdatedDate(artist.latest_added_at)}
                        </span>
                        <button
                          type="button"
                          onClick={() => void handlePlayArtist(artist)}
                          title={`播放 ${artist.name}`}
                          aria-label={`播放 ${artist.name}`}
                          className="melo-pressable rounded-md p-1.5 opacity-80 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] hover:opacity-100"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <Play className="h-3.5 w-3.5 fill-current" />
                        </button>
                      </div>
                    </div>
                  </div>
                )
              }

              const startIdx = virtualRow.index * metrics.columns
              const rowArtists = visibleArtists.slice(
                startIdx,
                startIdx + metrics.columns,
              )

              return (
                <div
                  key={virtualRow.index}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${virtualRow.start}px)`,
                    display: 'grid',
                    gridTemplateColumns: `repeat(${metrics.columns}, minmax(0, 1fr))`,
                    gap: `${metrics.gap}px`,
                  }}
                >
                  {rowArtists.map((artist) => (
                    <div
                      key={artist.id}
                      className="melo-card-lift group relative flex flex-col items-center rounded-[12px] border p-3.5 text-center hover:border-[var(--border-strong)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="relative aspect-square w-full max-w-[144px]">
                        <button
                          type="button"
                          onClick={() => setSelectedArtistId(artist.id)}
                          aria-label={`查看艺人 ${artist.name}`}
                          className="block h-full w-full rounded-full"
                        >
                          <ArtistAvatar
                            coverSongId={artist.cover_song_id}
                            name={artist.name}
                            sizeClass="h-full w-full transition duration-300 group-hover:scale-[1.03]"
                          />
                        </button>

                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation()
                            void handlePlayArtist(artist)
                          }}
                          title={`播放 ${artist.name}`}
                          aria-label={`播放 ${artist.name}`}
                          className="melo-pressable absolute right-1 bottom-1 flex h-9 w-9 translate-y-1 items-center justify-center rounded-full opacity-0 shadow-lg transition duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus:translate-y-0 focus:opacity-100"
                          style={{
                            background: 'var(--accent-primary)',
                            color: '#fff',
                          }}
                        >
                          <Play className="ml-0.5 h-4 w-4 fill-current" />
                        </button>
                      </div>

                      <button
                        type="button"
                        onClick={() => setSelectedArtistId(artist.id)}
                        className="mt-2.5 w-full min-w-0"
                      >
                        <div className="truncate text-[13px] font-semibold">
                          {artist.name}
                        </div>
                        <div
                          className="font-mono-num mt-0.5 truncate text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {artist.song_count} 首 · {artist.album_count} 张专辑
                        </div>
                      </button>
                    </div>
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>
    </section>
  )
}
