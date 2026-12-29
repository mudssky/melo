import { useQuery } from '@tanstack/react-query'
import { ArrowLeft, Disc3, Play, Search } from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  type AlbumItem,
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { usePlayerStore } from '../player/playerStore'
import { ContextStatsStrip } from '../stats/ContextStatsStrip'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import type { TagEditTarget } from './TagEditorDrawer'
import { TrackSortBar, TrackTable, trackRowToPlayable } from './TrackTable'
import { sortTrackItems, useViewSortPreference } from './useViewSortPreference'

type AlbumWallSort = 'recent' | 'title' | 'count' | 'year'

interface AlbumArtworkProps {
  coverSongId?: number | null
  title: string
  size?: 'thumb' | 'full'
  className?: string
}

/**
 * 专辑封面图组件：优先加载音频真实内嵌封面，无封面或加载失败时降级为克制的主题低饱和黑胶占位。
 */
function AlbumArtwork({
  coverSongId,
  title,
  size = 'thumb',
  className = '',
}: AlbumArtworkProps) {
  const [failed, setFailed] = useState(false)
  const hasImage = coverSongId != null && !failed

  return (
    <div
      className={`relative flex items-center justify-center overflow-hidden ${className}`}
      style={{
        background: 'var(--bg-elevated)',
        color: 'var(--text-muted)',
      }}
    >
      {hasImage ? (
        <img
          src={buildSongArtworkUrl(coverSongId, size)}
          alt={title}
          loading="lazy"
          onError={() => setFailed(true)}
          className="h-full w-full object-cover"
        />
      ) : (
        <div className="flex flex-col items-center justify-center gap-1.5 opacity-55">
          <Disc3 className="h-9 w-9 stroke-[1.4]" />
          <span className="max-w-[80%] truncate text-[10px]">暂无封面</span>
        </div>
      )}
    </div>
  )
}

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
    <section className="flex flex-1 flex-col overflow-hidden">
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

interface AlbumsViewProps {
  selectedAlbumId: number | null
  onSelectAlbum: (albumId: number | null) => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 专辑墙与专辑详情视图：展示真实音频内嵌封面、艺人/年份/曲目数、搜索与多维排序，点击卡片直达全宽专辑曲目表。
 *
 * # 参数
 * - `selectedAlbumId`：当前选中的专辑 ID（`null` 显示专辑墙）
 * - `onSelectAlbum`：选择或返回专辑墙回调
 * - `onEditTags`：打开内嵌标签编辑器回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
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
  const [wallSort, setWallSort] = useState<AlbumWallSort>('recent')

  const { data: albums = [], isLoading } = useQuery({
    queryKey: ['library-albums'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/albums')
      return unwrapApiData(resp)
    },
  })

  const visibleAlbums = useMemo(() => {
    const keyword = searchText.trim().toLowerCase()
    const filtered = keyword
      ? albums.filter(
          (a) =>
            a.title.toLowerCase().includes(keyword) ||
            (a.artist ?? '').toLowerCase().includes(keyword),
        )
      : albums

    return [...filtered].sort((a, b) => {
      switch (wallSort) {
        case 'recent': {
          const cmp = (b.latest_added_at ?? '').localeCompare(
            a.latest_added_at ?? '',
          )
          return cmp !== 0 ? cmp : a.title.localeCompare(b.title, 'zh-Hans-CN')
        }
        case 'count': {
          const cmp = (b.song_count ?? 0) - (a.song_count ?? 0)
          return cmp !== 0 ? cmp : a.title.localeCompare(b.title, 'zh-Hans-CN')
        }
        case 'year': {
          const cmp = (b.year ?? -1) - (a.year ?? -1)
          return cmp !== 0 ? cmp : a.title.localeCompare(b.title, 'zh-Hans-CN')
        }
        case 'title':
          return a.title.localeCompare(b.title, 'zh-Hans-CN')
        default:
          return 0
      }
    })
  }, [albums, searchText, wallSort])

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

  const handleQuickPlayAlbum = async (album: AlbumItem) => {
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
  }

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 顶栏：计数、排序与搜索 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex items-center gap-2">
          <span
            className="text-xs font-medium"
            style={{ color: 'var(--text-secondary)' }}
          >
            共 {visibleAlbums.length} 张专辑
          </span>
          <select
            aria-label="专辑墙排序"
            value={wallSort}
            onChange={(e) => setWallSort(e.target.value as AlbumWallSort)}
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
            placeholder="搜索专辑名或艺人…"
            className="h-8 w-52 rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </div>
      </div>

      {/* 专辑卡片网格 */}
      <div className="flex-1 overflow-y-auto p-4">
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
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(172px,1fr))] gap-4">
            {visibleAlbums.map((album) => (
              <div
                key={album.id}
                className="group relative flex flex-col rounded-[10px] border p-2.5 transition hover:border-[var(--border-strong)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="relative mb-2.5 aspect-square overflow-hidden rounded-lg border border-[var(--border-subtle)]">
                  <button
                    type="button"
                    onClick={() => onSelectAlbum(album.id)}
                    aria-label={`查看专辑 ${album.title}`}
                    className="block h-full w-full text-left"
                  >
                    <AlbumArtwork
                      coverSongId={album.cover_song_id}
                      title={album.title}
                      size="thumb"
                      className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
                    />
                  </button>

                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      void handleQuickPlayAlbum(album)
                    }}
                    title={`播放专辑「${album.title}」`}
                    aria-label={`播放专辑 ${album.title}`}
                    className="melo-pressable absolute right-2 bottom-2 flex h-9 w-9 items-center justify-center rounded-full shadow-md opacity-0 transition group-hover:opacity-100 focus:opacity-100"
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
                  onClick={() => onSelectAlbum(album.id)}
                  className="text-left"
                >
                  <div className="truncate text-[13px] font-semibold hover:text-[var(--accent-primary)]">
                    {album.title.trim() || '未知专辑'}
                  </div>
                  <div
                    className="mt-0.5 flex items-center justify-between gap-1 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    <span className="truncate">
                      {album.artist || '未知艺人'}
                    </span>
                    <span
                      className="font-mono-num shrink-0"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {album.song_count ?? 0} 首
                    </span>
                  </div>
                  {album.year && (
                    <div
                      className="font-mono-num mt-0.5 text-[10.5px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {album.year}
                    </div>
                  )}
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  )
}
