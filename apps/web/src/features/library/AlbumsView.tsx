import { useQuery } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  ArrowLeft,
  Disc3,
  LayoutGrid,
  LayoutList,
  ListMusic,
  Play,
  Rows3,
  Search,
  SquareStack,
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
  type AlbumItem,
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { MotionTabIndicator } from '../../components/MotionPrimitives'
import { usePlayerStore } from '../player/playerStore'
import { ContextStatsStrip } from '../stats/ContextStatsStrip'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import {
  ALBUM_WALL_SORT_STORAGE_KEY,
  ALBUM_WALL_VIEW_STORAGE_KEY,
  type AlbumWallSort,
  type AlbumWallViewMode,
  computeAlbumGridMetrics,
  computeMasonryLayout,
  filterAndSortAlbums,
  parseAlbumWallSort,
  parseAlbumWallViewMode,
  sliceVisibleMasonryItems,
} from './albumWallLayout'
import type { TagEditTarget } from './TagEditorDrawer'
import { TrackSortBar, TrackTable, trackRowToPlayable } from './TrackTable'
import { sortTrackItems, useViewSortPreference } from './useViewSortPreference'

const VIEW_MODE_OPTIONS: readonly {
  id: AlbumWallViewMode
  label: string
  hint: string
  icon: typeof LayoutGrid
}[] = [
  {
    id: 'poster',
    label: '纯封面海报',
    hint: '纯封面海报墙（默认 · 高密度拼贴）',
    icon: SquareStack,
  },
  {
    id: 'grid',
    label: '标准封面墙',
    hint: '标准封面墙（带外框信息卡）',
    icon: LayoutGrid,
  },
  {
    id: 'list',
    label: '详情列表',
    hint: '详情列表（高密度单行检索）',
    icon: LayoutList,
  },
  {
    id: 'masonry',
    label: '错落瀑布流',
    hint: '错落瀑布流（附带前 3 首曲目预览）',
    icon: Rows3,
  },
]

interface AlbumArtworkProps {
  coverSongId?: number | null
  title: string
  size?: 'thumb' | 'full'
  compact?: boolean
  className?: string
}

/**
 * 专辑封面图组件：异步解码 + 懒加载 + 平滑淡入，无封面或加载失败时降级为低饱和黑胶占位。
 */
const AlbumArtwork = memo(function AlbumArtwork({
  coverSongId,
  title,
  size = 'thumb',
  compact = false,
  className = '',
}: AlbumArtworkProps) {
  const src =
    coverSongId != null ? buildSongArtworkUrl(coverSongId, size) : null
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null)

  const hasImage = src != null && failedSrc !== src
  const isLoaded = src != null && loadedSrc === src

  return (
    <div
      className={`relative flex items-center justify-center overflow-hidden ${className}`}
      style={{
        background: 'var(--bg-elevated)',
        color: 'var(--text-muted)',
      }}
    >
      {hasImage ? (
        <>
          {!isLoaded && (
            <div className="pointer-events-none absolute inset-0 flex items-center justify-center opacity-40">
              <Disc3
                className={
                  compact ? 'h-4 w-4 stroke-[1.5]' : 'h-8 w-8 stroke-[1.35]'
                }
              />
            </div>
          )}
          <img
            src={src}
            alt={title}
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
        <div className="flex flex-col items-center justify-center gap-1 opacity-55">
          <Disc3
            className={
              compact ? 'h-4 w-4 stroke-[1.5]' : 'h-9 w-9 stroke-[1.4]'
            }
          />
          {!compact && (
            <span className="max-w-[80%] truncate text-[10px]">暂无封面</span>
          )}
        </div>
      )}
    </div>
  )
})

interface AlbumDetailViewProps {
  albumId: number
  onBack: () => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

function AlbumDetailView({
  albumId,
  onBack,
  onEditTags,
  onInspectSong,
  onNotify,
}: AlbumDetailViewProps) {
  const playFromList = usePlayerStore((s) => s.playFromList)
  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference(`album:${albumId}`, 'default', 'asc')

  const { data, isLoading, error } = useQuery({
    queryKey: ['library-album-detail', albumId],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/albums/{id}', {
        params: { path: { id: albumId } },
      })
      return unwrapApiData(resp)
    },
  })

  const sortedSongs = useMemo(() => {
    if (!data?.songs) return []
    return sortTrackItems(data.songs, sortBy, sortOrder)
  }, [data?.songs, sortBy, sortOrder])

  const handlePlayAlbum = (startIndex = 0) => {
    if (!data || sortedSongs.length === 0) {
      onNotify('该专辑当前暂无可播放曲目')
      return
    }
    playFromList(
      sortedSongs.map(trackRowToPlayable),
      startIndex,
      `专辑 · ${data.title}`,
      { kind: 'album', key: `album:${albumId}` },
    )
  }

  return (
    <section className="melo-view-enter flex flex-1 flex-col overflow-hidden">
      {/* 专辑详情顶栏 */}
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
            className="melo-pressable inline-flex h-8 shrink-0 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>专辑墙</span>
          </button>

          {data && (
            <>
              <AlbumArtwork
                key={data.cover_song_id ?? data.id}
                coverSongId={data.cover_song_id}
                title={data.title}
                size="thumb"
                compact
                className="h-12 w-12 shrink-0 rounded-lg border border-[var(--border-subtle)]"
              />
              <div className="min-w-0">
                <h2 className="truncate text-sm font-semibold">
                  {data.title.trim() || '未知专辑'}
                </h2>
                <div
                  className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <span className="truncate">{data.artist || '未知艺人'}</span>
                  {data.year && (
                    <>
                      <span className="opacity-45">·</span>
                      <span className="font-mono-num">{data.year}</span>
                    </>
                  )}
                  <span className="opacity-45">·</span>
                  <span
                    className="font-mono-num"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {data.song_count} 首
                  </span>
                </div>
              </div>
            </>
          )}
        </div>

        <div className="flex items-center gap-2">
          <TrackSortBar
            sortBy={sortBy}
            sortOrder={sortOrder}
            onChangeSort={setSort}
            onToggleOrder={toggleOrder}
          />
          <button
            type="button"
            disabled={sortedSongs.length === 0}
            onClick={() => handlePlayAlbum(0)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            <span>播放整张专辑</span>
          </button>
        </div>
      </div>

      {/* 专辑收听统计条 */}
      {sortedSongs.length > 0 && (
        <div
          className="shrink-0 border-b px-4 py-2"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
          }}
        >
          <ContextStatsStrip
            contextKind="album"
            contextKey={`album:${albumId}`}
            songIds={sortedSongs.map((s) => s.id)}
            onInspectSong={onInspectSong}
          />
        </div>
      )}

      {/* 全宽统一可排序虚拟滚动曲目表 */}
      <TrackTable
        songs={sortedSongs}
        sortBy={sortBy}
        sortOrder={sortOrder}
        onToggleColumnSort={toggleColumnSort}
        onPlayRow={handlePlayAlbum}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
        isLoading={isLoading}
        loadingText="正在加载专辑曲目…"
        errorText={
          error
            ? `加载专辑失败：${error instanceof Error ? error.message : String(error)}`
            : null
        }
        emptyText="该专辑暂无曲目"
      />
    </section>
  )
}

interface AlbumCardActionsProps {
  album: AlbumItem
  onSelect: (albumId: number) => void
  onQuickPlay: (album: AlbumItem) => void
}

/** 标准封面墙单卡（默认视图）。 */
const GridAlbumCard = memo(function GridAlbumCard({
  album,
  onSelect,
  onQuickPlay,
}: AlbumCardActionsProps) {
  const titleText = album.title.trim() || '未知专辑'
  return (
    <div
      className="melo-card-lift group relative flex h-full flex-col rounded-[10px] border p-2.5 hover:border-[var(--border-strong)]"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="relative mb-2.5 aspect-square overflow-hidden rounded-lg border border-[var(--border-subtle)]">
        <button
          type="button"
          onClick={() => onSelect(album.id)}
          aria-label={`查看专辑 ${titleText}`}
          className="block h-full w-full text-left"
        >
          <AlbumArtwork
            coverSongId={album.cover_song_id}
            title={titleText}
            size="thumb"
            className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
          />
        </button>

        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation()
            onQuickPlay(album)
          }}
          title={`播放专辑「${titleText}」`}
          aria-label={`播放专辑 ${titleText}`}
          className="melo-pressable absolute right-2 bottom-2 flex h-9 w-9 translate-y-1.5 items-center justify-center rounded-full opacity-0 shadow-md transition duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus:translate-y-0 focus:opacity-100"
          style={{
            background: 'var(--accent-primary)',
            color: '#fff',
          }}
        >
          <Play className="h-4 w-4 translate-x-0.5 fill-current" />
        </button>
      </div>

      <button
        type="button"
        onClick={() => onSelect(album.id)}
        className="min-w-0 text-left"
      >
        <div className="truncate text-[13px] font-semibold hover:text-[var(--accent-primary)]">
          {titleText}
        </div>
        <div
          className="mt-0.5 flex items-center justify-between gap-1 text-[11px]"
          style={{ color: 'var(--text-secondary)' }}
        >
          <span className="truncate">{album.artist || '未知艺人'}</span>
          <span
            className="font-mono-num shrink-0"
            style={{ color: 'var(--text-muted)' }}
          >
            {album.song_count ?? 0} 首
          </span>
        </div>
        <div
          className="font-mono-num mt-0.5 h-3.5 text-[10.5px]"
          style={{ color: 'var(--text-muted)' }}
        >
          {album.year ?? ''}
        </div>
      </button>
    </div>
  )
})

/** 纯封面海报墙单卡（高密度无边框拼贴，信息浮层克制呈现）。 */
const PosterAlbumCard = memo(function PosterAlbumCard({
  album,
  onSelect,
  onQuickPlay,
}: AlbumCardActionsProps) {
  const titleText = album.title.trim() || '未知专辑'
  return (
    <div className="group relative aspect-square overflow-hidden rounded-lg border border-[var(--border-subtle)] transition hover:border-[var(--border-strong)]">
      <button
        type="button"
        onClick={() => onSelect(album.id)}
        aria-label={`查看专辑 ${titleText}`}
        className="block h-full w-full text-left"
      >
        <AlbumArtwork
          coverSongId={album.cover_song_id}
          title={titleText}
          size="thumb"
          className="h-full w-full transition duration-300 group-hover:scale-[1.04]"
        />
        <div className="pointer-events-none absolute inset-x-0 bottom-0 bg-gradient-to-t from-black/85 via-black/45 to-transparent px-2.5 pt-8 pb-2 text-white">
          <div className="truncate text-xs font-semibold leading-tight drop-shadow-sm">
            {titleText}
          </div>
          <div className="mt-0.5 flex items-center justify-between gap-1 text-[10.5px] text-white/75 opacity-85 transition group-hover:opacity-100">
            <span className="truncate">{album.artist || '未知艺人'}</span>
            <span className="font-mono-num shrink-0">
              {album.song_count ?? 0} 首
            </span>
          </div>
        </div>
      </button>

      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation()
          onQuickPlay(album)
        }}
        title={`播放专辑「${titleText}」`}
        aria-label={`播放专辑 ${titleText}`}
        className="melo-pressable absolute top-2 right-2 flex h-8 w-8 items-center justify-center rounded-full opacity-0 shadow-md transition group-hover:opacity-100 focus:opacity-100"
        style={{
          background: 'var(--accent-primary)',
          color: '#fff',
        }}
      >
        <Play className="h-3.5 w-3.5 translate-x-0.5 fill-current" />
      </button>
    </div>
  )
})

/** 详情列表单行（单行高密度表格，适合按标题/艺人/年份快速对照）。 */
const ListAlbumRow = memo(function ListAlbumRow({
  album,
  onSelect,
  onQuickPlay,
}: AlbumCardActionsProps) {
  const titleText = album.title.trim() || '未知专辑'
  return (
    <div
      className="group flex h-[56px] items-center gap-3 rounded-lg border px-2.5 transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <button
        type="button"
        onClick={() => onSelect(album.id)}
        aria-label={`查看专辑 ${titleText}`}
        className="flex min-w-0 flex-1 items-center gap-3 text-left"
      >
        <AlbumArtwork
          coverSongId={album.cover_song_id}
          title={titleText}
          size="thumb"
          compact
          className="h-10 w-10 shrink-0 rounded-md border border-[var(--border-subtle)]"
        />
        <div className="min-w-0 flex-[2]">
          <div className="truncate text-[13px] font-medium group-hover:text-[var(--accent-primary)]">
            {titleText}
          </div>
          <div
            className="truncate text-[11px] sm:hidden"
            style={{ color: 'var(--text-secondary)' }}
          >
            {album.artist || '未知艺人'}
          </div>
        </div>
        <div
          className="hidden min-w-0 flex-1 truncate text-xs sm:block"
          style={{ color: 'var(--text-secondary)' }}
        >
          {album.artist || '未知艺人'}
        </div>
        <div
          className="font-mono-num hidden w-14 shrink-0 text-right text-xs md:block"
          style={{ color: 'var(--text-muted)' }}
        >
          {album.year ?? '—'}
        </div>
        <div
          className="font-mono-num w-14 shrink-0 text-right text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          {album.song_count ?? 0} 首
        </div>
      </button>

      <button
        type="button"
        onClick={() => onQuickPlay(album)}
        title={`播放专辑「${titleText}」`}
        aria-label={`播放专辑 ${titleText}`}
        className="melo-pressable flex h-7 w-7 shrink-0 items-center justify-center rounded-full border transition hover:border-transparent hover:bg-[var(--accent-primary)] hover:text-white"
        style={{
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-secondary)',
        }}
      >
        <Play className="h-3.5 w-3.5 translate-x-0.5 fill-current" />
      </button>
    </div>
  )
})

/** 错落瀑布流单卡（4A：封面 + 专辑信息 + 真实前 3 首曲目预览，形成自然高低差）。 */
const MasonryAlbumCard = memo(function MasonryAlbumCard({
  album,
  onSelect,
  onQuickPlay,
}: AlbumCardActionsProps) {
  const titleText = album.title.trim() || '未知专辑'
  const previews = (album.preview_tracks ?? []).slice(0, 3)
  const remainingCount = Math.max(0, (album.song_count ?? 0) - previews.length)

  return (
    <div
      className="melo-card-lift group relative flex h-full flex-col overflow-hidden rounded-[12px] border hover:border-[var(--border-strong)]"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="relative aspect-square w-full overflow-hidden border-b border-[var(--border-subtle)]">
        <button
          type="button"
          onClick={() => onSelect(album.id)}
          aria-label={`查看专辑 ${titleText}`}
          className="block h-full w-full text-left"
        >
          <AlbumArtwork
            coverSongId={album.cover_song_id}
            title={titleText}
            size="thumb"
            className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
          />
        </button>

        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation()
            onQuickPlay(album)
          }}
          title={`播放专辑「${titleText}」`}
          aria-label={`播放专辑 ${titleText}`}
          className="melo-pressable absolute right-2.5 bottom-2.5 flex h-9 w-9 translate-y-1.5 items-center justify-center rounded-full opacity-0 shadow-md transition duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus:translate-y-0 focus:opacity-100"
          style={{
            background: 'var(--accent-primary)',
            color: '#fff',
          }}
        >
          <Play className="h-4 w-4 translate-x-0.5 fill-current" />
        </button>
      </div>

      <button
        type="button"
        onClick={() => onSelect(album.id)}
        className="flex flex-1 flex-col px-3 py-2.5 text-left"
      >
        <div className="truncate text-[13.5px] font-semibold hover:text-[var(--accent-primary)]">
          {titleText}
        </div>
        <div
          className="mt-0.5 flex items-center justify-between gap-1.5 text-[11px]"
          style={{ color: 'var(--text-secondary)' }}
        >
          <span className="truncate">{album.artist || '未知艺人'}</span>
          <span
            className="font-mono-num shrink-0"
            style={{ color: 'var(--text-muted)' }}
          >
            {album.year ? `${album.year} · ` : ''}
            {album.song_count ?? 0} 首
          </span>
        </div>

        {previews.length > 0 && (
          <div
            className="mt-2.5 space-y-1 border-t pt-2"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            {previews
              .map((trackTitle, order) => ({
                id: `${album.id}:${trackTitle}:${order + 1}`,
                order: order + 1,
                trackTitle,
              }))
              .map((item) => (
                <div
                  key={item.id}
                  className="flex items-center gap-1.5 text-[11.5px] leading-5"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <span
                    className="font-mono-num w-3.5 shrink-0 text-[10px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {item.order}.
                  </span>
                  <span className="truncate">{item.trackTitle}</span>
                </div>
              ))}
            {remainingCount > 0 && (
              <div
                className="flex items-center gap-1 pt-0.5 text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
                <ListMusic className="h-3 w-3 shrink-0 opacity-70" />
                <span>其余 {remainingCount} 首曲目</span>
              </div>
            )}
          </div>
        )}
      </button>
    </div>
  )
})

interface AlbumsViewProps {
  selectedAlbumId: number | null
  onSelectAlbum: (albumId: number | null) => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 专辑墙与专辑详情视图：
 * - 支持 4 种展示方式（默认标准封面墙 / 纯封面海报墙 / 详情列表 / 带曲目预览的错落瀑布流）并记忆偏好；
 * - 全视图接入虚拟滚动、异步图片解码与缓存中文排序，千级专辑切换不阻塞全局歌词动画。
 */
export function AlbumsView({
  selectedAlbumId,
  onSelectAlbum,
  onEditTags,
  onInspectSong,
  onNotify,
}: AlbumsViewProps) {
  const playFromList = usePlayerStore((s) => s.playFromList)
  const [searchText, setSearchText] = useState('')
  const deferredSearch = useDeferredValue(searchText)

  const [viewMode, setViewMode] = useState<AlbumWallViewMode>(() => {
    if (typeof window === 'undefined') return 'poster'
    return parseAlbumWallViewMode(
      window.localStorage.getItem(ALBUM_WALL_VIEW_STORAGE_KEY),
    )
  })
  const [wallSort, setWallSort] = useState<AlbumWallSort>(() => {
    if (typeof window === 'undefined') return 'recent'
    return parseAlbumWallSort(
      window.localStorage.getItem(ALBUM_WALL_SORT_STORAGE_KEY),
    )
  })

  const scrollParentRef = useRef<HTMLDivElement | null>(null)
  const scrollRafRef = useRef<number | null>(null)
  const [viewport, setViewport] = useState({ width: 960, height: 720 })
  const [masonryScrollTop, setMasonryScrollTop] = useState(0)

  const { data: albums = [], isLoading } = useQuery({
    queryKey: ['library-albums'],
    staleTime: 60_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/albums')
      return unwrapApiData(resp)
    },
  })

  const visibleAlbums = useMemo(
    () => filterAndSortAlbums(albums, deferredSearch, wallSort),
    [albums, deferredSearch, wallSort],
  )

  // 追踪滚动视口宽高（用于按列分桶与虚拟瀑布流裁剪）
  useEffect(() => {
    const el = scrollParentRef.current
    if (!el || selectedAlbumId != null) return

    const updateSize = () => {
      const nextWidth = Math.max(260, el.clientWidth - 32)
      const nextHeight = Math.max(320, el.clientHeight)
      setViewport((prev) =>
        Math.abs(prev.width - nextWidth) <= 1 &&
        Math.abs(prev.height - nextHeight) <= 1
          ? prev
          : { width: nextWidth, height: nextHeight },
      )
    }

    updateSize()
    if (typeof ResizeObserver === 'undefined') return
    const observer = new ResizeObserver(updateSize)
    observer.observe(el)
    return () => observer.disconnect()
  }, [selectedAlbumId])

  useEffect(() => {
    return () => {
      if (scrollRafRef.current != null) {
        window.cancelAnimationFrame(scrollRafRef.current)
      }
    }
  }, [])

  const handleChangeViewMode = useCallback((next: AlbumWallViewMode) => {
    setViewMode(next)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ALBUM_WALL_VIEW_STORAGE_KEY, next)
    }
    if (scrollParentRef.current) {
      scrollParentRef.current.scrollTop = 0
    }
    setMasonryScrollTop(0)
  }, [])

  const handleChangeSort = useCallback((next: AlbumWallSort) => {
    setWallSort(next)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ALBUM_WALL_SORT_STORAGE_KEY, next)
    }
  }, [])

  const handleQuickPlayAlbum = useCallback(
    async (album: AlbumItem) => {
      try {
        const api = createApiClient()
        const resp = await api.GET('/api/library/albums/{id}', {
          params: { path: { id: album.id } },
        })
        const detail = unwrapApiData(resp)
        if (detail.songs.length === 0) {
          onNotify(`专辑「${album.title}」当前为空`)
          return
        }
        playFromList(
          detail.songs.map(trackRowToPlayable),
          0,
          `专辑 · ${album.title}`,
          { kind: 'album', key: `album:${album.id}` },
        )
        onNotify(`开始播放专辑「${album.title}」（${detail.songs.length} 首）`)
      } catch (err) {
        onNotify(
          `加载专辑失败：${err instanceof Error ? err.message : String(err)}`,
        )
      }
    },
    [onNotify, playFromList],
  )

  // Grid / Poster / List 行虚拟滚动计算
  const gridMetrics = useMemo(
    () => computeAlbumGridMetrics(viewport.width, viewMode),
    [viewport.width, viewMode],
  )
  const rowCount =
    viewMode === 'masonry'
      ? 0
      : Math.ceil(visibleAlbums.length / gridMetrics.columns)

  const rowVirtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollParentRef.current,
    estimateSize: () => gridMetrics.rowHeight,
    overscan: 3,
  })

  // 列宽或视图模式变动时刷新虚拟行高缓存
  useEffect(() => {
    if (viewMode !== 'masonry' && gridMetrics.rowHeight > 0) {
      rowVirtualizer.measure()
    }
  }, [gridMetrics.rowHeight, viewMode, rowVirtualizer])

  // Masonry 瀑布流预计算 + 可视区虚拟裁剪
  const masonryLayout = useMemo(() => {
    if (viewMode !== 'masonry') return null
    return computeMasonryLayout(visibleAlbums, viewport.width)
  }, [viewMode, visibleAlbums, viewport.width])

  const visibleMasonryItems = useMemo(() => {
    if (!masonryLayout) return []
    return sliceVisibleMasonryItems(
      masonryLayout.items,
      masonryScrollTop,
      viewport.height,
    )
  }, [masonryLayout, masonryScrollTop, viewport.height])

  const handleScroll = useCallback(() => {
    if (viewMode !== 'masonry') return
    if (scrollRafRef.current != null) return
    scrollRafRef.current = window.requestAnimationFrame(() => {
      scrollRafRef.current = null
      if (scrollParentRef.current) {
        setMasonryScrollTop(scrollParentRef.current.scrollTop)
      }
    })
  }, [viewMode])

  if (selectedAlbumId != null) {
    return (
      <AlbumDetailView
        albumId={selectedAlbumId}
        onBack={() => onSelectAlbum(null)}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
      />
    )
  }

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 顶栏：计数、排序、视图切换与搜索 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <span
            className="text-xs font-medium"
            style={{ color: 'var(--text-secondary)' }}
          >
            共 {visibleAlbums.length} 张专辑
          </span>
          <select
            aria-label="专辑墙排序"
            value={wallSort}
            onChange={(e) => handleChangeSort(e.target.value as AlbumWallSort)}
            className="h-7 cursor-pointer rounded-md border px-2 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <option value="recent">排序：最近加入</option>
            <option value="count">排序：曲目数最多</option>
            <option value="year">排序：发行年份</option>
            <option value="title">排序：专辑名称</option>
          </select>

          <fieldset
            aria-label="专辑墙展示方式"
            className="inline-flex items-center rounded-md border p-0.5"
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
                  aria-pressed={active}
                  aria-label={opt.label}
                  title={opt.hint}
                  onClick={() => handleChangeViewMode(opt.id)}
                  className="relative inline-flex h-6 items-center gap-1 rounded px-2 text-[11px] font-medium transition-colors"
                  style={{
                    color: active
                      ? 'var(--accent-primary)'
                      : 'var(--text-muted)',
                  }}
                >
                  {active && (
                    <MotionTabIndicator
                      layoutId="album-wall-view-mode"
                      className="rounded"
                      style={{ background: 'var(--accent-soft)' }}
                    />
                  )}
                  <Icon className="relative z-10 h-3.5 w-3.5" />
                  <span className="relative z-10 hidden lg:inline">
                    {opt.label}
                  </span>
                </button>
              )
            })}
          </fieldset>
        </div>

        <div className="relative flex items-center">
          <Search
            className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
            style={{ color: 'var(--text-muted)' }}
          />
          <input
            type="search"
            value={searchText}
            onChange={(e) => setSearchText(e.target.value)}
            placeholder="搜索专辑、艺人或曲目…"
            className="h-8 w-52 rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </div>
      </div>

      {/* 详情列表视图表头（列宽与 ListAlbumRow 严格 1:1 对齐，支持点击表头切排序） */}
      {viewMode === 'list' && !isLoading && visibleAlbums.length > 0 && (
        <div
          className="flex shrink-0 items-center gap-3 border-b px-[26px] py-2 text-[11px] font-medium select-none"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
            color: 'var(--text-muted)',
          }}
        >
          <span className="w-10 shrink-0 text-center">封面</span>
          <button
            type="button"
            onClick={() => handleChangeSort('title')}
            className="min-w-0 flex-[2] truncate text-left transition hover:text-[var(--text-primary)]"
            style={{
              color: wallSort === 'title' ? 'var(--accent-primary)' : undefined,
            }}
          >
            专辑{wallSort === 'title' ? ' ↓' : ''}
          </button>
          <span className="hidden min-w-0 flex-1 truncate sm:block">艺人</span>
          <button
            type="button"
            onClick={() => handleChangeSort('year')}
            className="hidden w-14 shrink-0 text-right transition hover:text-[var(--text-primary)] md:block"
            style={{
              color: wallSort === 'year' ? 'var(--accent-primary)' : undefined,
            }}
          >
            年份{wallSort === 'year' ? ' ↓' : ''}
          </button>
          <button
            type="button"
            onClick={() => handleChangeSort('count')}
            className="w-14 shrink-0 text-right transition hover:text-[var(--text-primary)]"
            style={{
              color: wallSort === 'count' ? 'var(--accent-primary)' : undefined,
            }}
          >
            曲目数{wallSort === 'count' ? ' ↓' : ''}
          </button>
          <span className="w-7 shrink-0 text-center">播放</span>
        </div>
      )}

      {/* 虚拟滚动专辑画布 */}
      <div
        ref={scrollParentRef}
        onScroll={handleScroll}
        className="flex-1 overflow-y-auto p-4"
      >
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在读取专辑墙…
          </div>
        ) : visibleAlbums.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            {searchText.trim() ? '没有匹配的专辑' : '暂无专辑数据'}
          </div>
        ) : viewMode === 'masonry' && masonryLayout ? (
          <div
            className="relative w-full"
            style={{ height: `${masonryLayout.totalHeight}px` }}
          >
            {visibleMasonryItems.map((item) => (
              <div
                key={item.album.id}
                style={{
                  position: 'absolute',
                  top: 0,
                  left: 0,
                  width: `${item.width}px`,
                  height: `${item.height}px`,
                  transform: `translate3d(${item.left}px, ${item.top}px, 0)`,
                }}
              >
                <MasonryAlbumCard
                  album={item.album}
                  onSelect={onSelectAlbum}
                  onQuickPlay={handleQuickPlayAlbum}
                />
              </div>
            ))}
          </div>
        ) : (
          <div
            className="relative w-full"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          >
            {rowVirtualizer.getVirtualItems().map((virtualRow) => {
              const startIndex = virtualRow.index * gridMetrics.columns
              const rowAlbums = visibleAlbums.slice(
                startIndex,
                startIndex + gridMetrics.columns,
              )

              return (
                <div
                  key={virtualRow.key}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${virtualRow.start}px)`,
                    paddingBottom: `${gridMetrics.gap}px`,
                  }}
                >
                  {viewMode === 'list' ? (
                    rowAlbums.map((album) => (
                      <ListAlbumRow
                        key={album.id}
                        album={album}
                        onSelect={onSelectAlbum}
                        onQuickPlay={handleQuickPlayAlbum}
                      />
                    ))
                  ) : (
                    <div
                      className="grid"
                      style={{
                        gridTemplateColumns: `repeat(${gridMetrics.columns}, minmax(0, 1fr))`,
                        gap: `${gridMetrics.gap}px`,
                      }}
                    >
                      {rowAlbums.map((album) =>
                        viewMode === 'poster' ? (
                          <PosterAlbumCard
                            key={album.id}
                            album={album}
                            onSelect={onSelectAlbum}
                            onQuickPlay={handleQuickPlayAlbum}
                          />
                        ) : (
                          <GridAlbumCard
                            key={album.id}
                            album={album}
                            onSelect={onSelectAlbum}
                            onQuickPlay={handleQuickPlayAlbum}
                          />
                        ),
                      )}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )}
      </div>
    </section>
  )
}
