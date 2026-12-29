import { useInfiniteQuery } from '@tanstack/react-query'
import { FolderPlus, Heart, Search, Sparkles } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema.d.ts'
import { usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { LibraryRootsPanel } from './LibraryRootsPanel'
import type { TagEditTarget } from './TagEditorDrawer'
import { TrackSortBar, TrackTable, trackRowToPlayable } from './TrackTable'
import { useViewSortPreference } from './useViewSortPreference'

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
 * - `onEditTags`：打开内嵌标签编辑器抽屉回调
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
  const [lyricsOnly, setLyricsOnly] = useState(false)
  const [favoritesOnly, setFavoritesOnly] = useState(false)
  const [minRating, setMinRating] = useState(0)
  const [scanOpen, setScanOpen] = useState(false)

  const viewKey = preset === 'favorites' ? 'favorites' : 'library'
  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference(viewKey, 'added_at', 'desc')

  const playFromList = usePlayerStore((s) => s.playFromList)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)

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
      if (trimmedQuery) {
        const resp = await api.GET('/api/library/search', {
          signal,
          params: {
            query: {
              query: trimmedQuery,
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
    playFromList(playable, start, label)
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
              className="h-8 w-52 rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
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

      {/* 统一虚拟滚动曲目表格 */}
      <TrackTable
        songs={visibleSongs}
        sortBy={sortBy}
        sortOrder={sortOrder}
        onToggleColumnSort={(col) => {
          playSeq.current++
          toggleColumnSort(col)
        }}
        onPlayRow={(idx) => void handlePlayRow(idx)}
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
        footerHint={isFetching && !isLoading ? '正在加载更多曲目…' : null}
      />
    </section>
  )
}
