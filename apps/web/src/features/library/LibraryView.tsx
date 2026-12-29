import { useInfiniteQuery } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  FolderPlus,
  Heart,
  ListPlus,
  Pause,
  Play,
  Search,
  Sparkles,
  Tag,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  type SongSummary,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema.d.ts'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { type PlayableTrack, usePlayerStore } from '../player/playerStore'
import { LibraryRootsPanel } from './LibraryRootsPanel'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from './PreferenceControls'
import type { TagEditTarget } from './TagEditorDrawer'

interface LibraryViewProps {
  /** 视图预设：`'all'` 为全部歌曲，`'favorites'` 为「我喜欢的音乐」快捷视图。 */
  preset?: 'all' | 'favorites'
  onEditTags: (target: TagEditTarget) => void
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
 * 将曲库摘要条目转换为播放器统一曲目结构。
 *
 * # 参数
 * - `song`：后端返回的 `LibrarySongSummary`
 *
 * # 返回值
 * - `PlayableTrack`：可播放曲目对象
 */
function toPlayableTrack(song: SongSummary): PlayableTrack {
  return {
    id: song.id,
    title: song.title,
    artist: song.artist ?? '未知艺人',
    durationSeconds: song.duration_seconds,
    lyricsSourceKind: song.lyrics_source_kind,
    isFavorite: Boolean(song.is_favorite),
    rating: song.rating ?? 0,
  }
}

/**
 * 高密度曲库工作台：受控虚拟滚动容器（`@tanstack/react-virtual`）+ `sticky` 吸顶表头 + FTS5 检索 + 喜欢/半星评分过滤 + 扫描导入。
 *
 * # 参数
 * - `preset`：视图预设（`'all'` / `'favorites'`）
 * - `onEditTags`：打开内嵌标签编辑器抽屉回调
 * - `onNotify`：轻量 Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LibraryView({
  preset = 'all',
  onEditTags,
  onNotify,
}: LibraryViewProps) {
  const scrollContainerRef = useRef<HTMLDivElement | null>(null)
  const [searchText, setSearchText] = useState('')
  const [lyricsOnly, setLyricsOnly] = useState(false)
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const [minRating, setMinRating] = useState(0)
  const [scanOpen, setScanOpen] = useState(false)
  const preferenceMutation = useSongPreferenceMutation(onNotify)

  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const playFromList = usePlayerStore((s) => s.playFromList)
  const insertPlayNext = usePlayerStore((s) => s.insertPlayNext)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)

  const currentSongId =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]?.id
      : null

  const trimmedQuery = searchText.trim()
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
      trimmedQuery,
      effectiveFavoriteFilter,
      effectiveMinRating ?? 0,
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
      if (trimmedQuery) {
        const resp = await api.GET('/api/library/search', {
          signal,
          params: {
            query: {
              query: trimmedQuery,
              limit: 500,
              offset: pageParam,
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

  const rowVirtualizer = useVirtualizer({
    count: visibleSongs.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 44,
    overscan: 10,
  })

  const rows = rowVirtualizer.getVirtualItems()
  const lastRow = rows.at(-1)?.index ?? -1
  const playSeq = useRef(0)
  useEffect(() => {
    if (
      hasNextPage &&
      !isFetching &&
      !isError &&
      lastRow >= visibleSongs.length - 12
    ) {
      void fetchNextPage()
    }
  }, [
    hasNextPage,
    isFetching,
    isError,
    lastRow,
    visibleSongs.length,
    fetchNextPage,
  ])
  useEffect(() => {
    return () => {
      playSeq.current++
    }
  }, [])

  // 只有明确从「全部/搜索」播放时才补齐尚未滚动到的页面，避免截短播放队列。
  const handlePlayRow = async (index: number) => {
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
      .map(toPlayableTrack)
    const start = playable.findIndex((track) => track.id === target)
    if (start < 0) return
    const label = trimmedQuery
      ? `搜索「${trimmedQuery}」`
      : effectiveFavoriteFilter
        ? '我喜欢的音乐'
        : effectiveMinRating
          ? `精选 ≥ ${(effectiveMinRating / 2).toFixed(1)}★`
          : '全部歌曲'
    playFromList(playable, start, label)
  }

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

          {preset === 'all' && (
            <button
              type="button"
              onClick={() => setScanOpen((prev) => !prev)}
              className="inline-flex items-center gap-1 rounded-full border px-3 py-1 text-xs transition hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <FolderPlus className="h-3.5 w-3.5" />
              <span>曲库目录与扫描</span>
            </button>
          )}
        </div>

        <div className="flex items-center gap-2">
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
              placeholder="搜索曲目、艺人或 rating>=4.5…"
              className="h-8 w-56 rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>
          <button
            type="button"
            onClick={() => setImmersiveOpen(true)}
            className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md px-3 text-xs font-medium"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            <Sparkles className="h-3.5 w-3.5" />
            <span>歌词播放页 (L)</span>
          </button>
        </div>
      </div>

      {/* Library Roots & Background Incremental Scan Panel */}
      {scanOpen && (
        <LibraryRootsPanel
          compact
          onNotify={onNotify}
          onClose={() => setScanOpen(false)}
        />
      )}

      {/* Controlled Virtual Scroll Container with Sticky Table Header */}
      <div
        ref={scrollContainerRef}
        className="relative flex-1 overflow-y-auto"
        style={{ background: 'var(--bg-surface)' }}
      >
        <div
          className="sticky top-0 z-10 grid h-8.5 grid-cols-[40px_minmax(180px,2fr)_148px_78px_56px_128px] items-center border-b px-4 text-[11px] font-medium backdrop-blur-md"
          style={{
            background: 'color-mix(in srgb, var(--bg-canvas) 93%, transparent)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          <span>#</span>
          <span>曲目 / 艺人</span>
          <span>喜欢 / 评分</span>
          <span>歌词真源</span>
          <span className="text-right">时长</span>
          <span className="text-right">操作</span>
        </div>

        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载曲库索引…
          </div>
        ) : isError ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--signal-danger)' }}
          >
            无法连接 Melo daemon（
            {error instanceof Error ? error.message : '网络错误'}
            ），请在「设置」检查地址或 Bearer Token。
          </div>
        ) : visibleSongs.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            {effectiveFavoriteFilter
              ? '还没有红心喜欢的曲目，点击曲目行或播放栏的红心图标即可收藏。'
              : minRating > 0
                ? '当前星级筛选下暂无曲目，可降低最低星级或先给曲目打分。'
                : '暂无曲目，点击上方「曲库目录与扫描」导入本地音频，或前往「插件」一键收入曲库。'}
          </div>
        ) : (
          <div
            className="relative w-full"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          >
            {rows.map((vRow) => {
              const song = visibleSongs[vRow.index]
              if (!song) return null
              const active = song.id === currentSongId
              const hasLyrics =
                song.lyrics_source_kind && song.lyrics_source_kind !== 'none'
              const isFavorite = Boolean(song.is_favorite)
              const rating = song.rating ?? 0

              return (
                <div
                  key={song.id}
                  className="group absolute left-0 right-0 grid h-[44px] grid-cols-[40px_minmax(180px,2fr)_148px_78px_56px_128px] items-center border-b px-4 transition hover:bg-[var(--bg-hover)]"
                  style={{
                    transform: `translateY(${vRow.start}px)`,
                    borderColor: 'var(--border-subtle)',
                    background: active ? 'var(--accent-soft)' : undefined,
                  }}
                >
                  <button
                    type="button"
                    onClick={() => handlePlayRow(vRow.index)}
                    className="font-mono-num flex h-full items-center text-left text-[11px]"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-muted)',
                      fontWeight: active ? 600 : 400,
                    }}
                    aria-label={`播放 ${song.title}`}
                  >
                    {active ? (
                      isPlaying ? (
                        <Pause className="h-3.5 w-3.5" />
                      ) : (
                        <Play className="h-3.5 w-3.5" />
                      )
                    ) : (
                      vRow.index + 1
                    )}
                  </button>

                  <button
                    type="button"
                    onClick={() => handlePlayRow(vRow.index)}
                    className="flex min-w-0 items-center gap-2.5 pr-3 text-left"
                  >
                    <div
                      className="flex h-7.5 w-7.5 shrink-0 items-center justify-center overflow-hidden rounded-[5px] text-[10px] font-semibold text-white"
                      style={{ background: coverFallbackGradient(song.title) }}
                    >
                      <img
                        src={buildSongArtworkUrl(song.id, 'thumb')}
                        alt=""
                        loading="lazy"
                        onError={(e) => {
                          e.currentTarget.style.display = 'none'
                        }}
                        className="h-full w-full object-cover"
                      />
                    </div>
                    <div className="min-w-0">
                      <div
                        className="truncate font-medium"
                        style={{
                          color: active
                            ? 'var(--accent-primary)'
                            : 'var(--text-primary)',
                        }}
                      >
                        {song.title}
                      </div>
                      <div
                        className="truncate text-[11.5px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {song.artist ?? '未知艺人'}
                      </div>
                    </div>
                  </button>

                  <div className="flex items-center gap-1.5">
                    <FavoriteButton
                      isFavorite={isFavorite}
                      label={song.title}
                      onToggle={() =>
                        preferenceMutation.mutate({
                          songId: song.id,
                          isFavorite: !isFavorite,
                        })
                      }
                    />
                    <HalfStarRating
                      value={rating}
                      ariaLabel={`${song.title} 评分`}
                      onChange={(nextRating) =>
                        preferenceMutation.mutate({
                          songId: song.id,
                          rating: nextRating,
                        })
                      }
                    />
                  </div>

                  <div>
                    <span
                      className="font-mono-num inline-block rounded border px-1.5 py-0.5 text-[10px]"
                      style={{
                        borderColor: hasLyrics
                          ? 'rgba(15, 138, 100, 0.35)'
                          : 'var(--border-subtle)',
                        color: hasLyrics
                          ? 'var(--signal-exclusive)'
                          : 'var(--text-muted)',
                      }}
                    >
                      {hasLyrics
                        ? song.lyrics_source_kind.toUpperCase()
                        : 'NONE'}
                    </span>
                  </div>

                  <span
                    className="font-mono-num text-right text-xs"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {formatDuration(song.duration_seconds)}
                  </span>

                  <div className="flex items-center justify-end gap-1 opacity-25 transition group-hover:opacity-100">
                    <button
                      type="button"
                      onClick={() => {
                        insertPlayNext(toPlayableTrack(song))
                        onNotify(`已设为下一首播放：${song.title}`)
                      }}
                      className="inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[11px] hover:border-[var(--border-strong)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                      title="插播到当前曲目之后"
                    >
                      <ListPlus className="h-3 w-3" />
                      <span>下一首</span>
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        onEditTags({
                          id: song.id,
                          title: song.title,
                          artist: song.artist,
                        })
                      }
                      className="inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[11px] hover:border-[var(--border-strong)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                      title="原子写回内嵌标签与 LRC 歌词"
                    >
                      <Tag className="h-3 w-3" />
                      <span>标签</span>
                    </button>
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </div>
    </section>
  )
}
