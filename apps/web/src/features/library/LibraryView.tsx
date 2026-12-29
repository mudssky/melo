import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  FolderPlus,
  ListPlus,
  Pause,
  Play,
  Search,
  Sparkles,
  Tag,
} from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  type SongSummary,
  unwrapApiData,
} from '../../api/client'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { type PlayableTrack, usePlayerStore } from '../player/playerStore'

interface LibraryViewProps {
  onEditTags: (songId: number) => void
  onNotify: (msg: string) => void
}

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
  }
}

/**
 * 高密度曲库工作台：受控虚拟滚动容器（`@tanstack/react-virtual`）+ `sticky` 吸顶表头 + FTS5 检索 + 扫描导入。
 *
 * # 参数
 * - `onEditTags`：打开内嵌标签编辑器抽屉回调
 * - `onNotify`：轻量 Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LibraryView({ onEditTags, onNotify }: LibraryViewProps) {
  const queryClient = useQueryClient()
  const scrollContainerRef = useRef<HTMLDivElement | null>(null)
  const [searchText, setSearchText] = useState('')
  const [lyricsOnly, setLyricsOnly] = useState(false)
  const [scanInput, setScanInput] = useState('')
  const [scanOpen, setScanOpen] = useState(false)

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

  const {
    data: songPage,
    isLoading,
    isError,
    error,
  } = useQuery({
    queryKey: ['library-songs', trimmedQuery],
    queryFn: async () => {
      const api = createApiClient()
      if (trimmedQuery) {
        const resp = await api.GET('/api/library/search', {
          params: { query: { query: trimmedQuery, limit: 500, offset: 0 } },
        })
        return unwrapApiData(resp)
      }
      const resp = await api.GET('/api/library/songs', {
        params: { query: { limit: 500, offset: 0 } },
      })
      return unwrapApiData(resp)
    },
  })

  const scanMutation = useMutation({
    mutationFn: async (path: string) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/scan', { body: { path } })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setScanOpen(false)
      setScanInput('')
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
      onNotify(`扫描完成：共索引 ${res.song_count} 首曲目`)
    },
    onError: (err) => {
      onNotify(`扫描失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const visibleSongs = useMemo(() => {
    const items = songPage?.items ?? []
    if (!lyricsOnly) return items
    return items.filter(
      (song) => song.lyrics_source_kind && song.lyrics_source_kind !== 'none',
    )
  }, [songPage, lyricsOnly])

  const rowVirtualizer = useVirtualizer({
    count: visibleSongs.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 44,
    overscan: 10,
  })

  const handlePlayRow = (index: number) => {
    const playable = visibleSongs.map(toPlayableTrack)
    const label = trimmedQuery ? `搜索「${trimmedQuery}」` : '全部歌曲'
    playFromList(playable, index, label)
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
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => setLyricsOnly(false)}
            className="rounded-full border px-3 py-1 text-xs transition"
            style={{
              background: !lyricsOnly ? 'var(--bg-surface)' : 'transparent',
              borderColor: !lyricsOnly
                ? 'var(--border-strong)'
                : 'var(--border-subtle)',
              color: !lyricsOnly
                ? 'var(--text-primary)'
                : 'var(--text-secondary)',
              fontWeight: !lyricsOnly ? 500 : 400,
            }}
          >
            全部 ({songPage?.total ?? visibleSongs.length})
          </button>
          <button
            type="button"
            onClick={() => setLyricsOnly(true)}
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
            <span>扫描目录</span>
          </button>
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
              onChange={(e) => setSearchText(e.target.value)}
              placeholder="FTS5 实时过滤曲目 / 艺人…"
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
            className="inline-flex h-8 items-center gap-1 rounded-md px-3 text-xs font-medium"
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

      {/* Inline Scan Panel */}
      {scanOpen && (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            const target = scanInput.trim()
            if (target) scanMutation.mutate(target)
          }}
          className="flex shrink-0 items-center gap-2 border-b px-4 py-2"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <input
            type="text"
            value={scanInput}
            onChange={(e) => setScanInput(e.target.value)}
            placeholder="输入本地曲库绝对路径（只读扫描，例如 /mnt/data/MusicLibrary）"
            className="h-8 flex-1 rounded-md border px-3 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <button
            type="submit"
            disabled={scanMutation.isPending}
            className="h-8 rounded-md px-3 text-xs font-medium"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            {scanMutation.isPending ? '扫描中…' : '开始扫描'}
          </button>
        </form>
      )}

      {/* Controlled Virtual Scroll Container with Sticky Table Header */}
      <div
        ref={scrollContainerRef}
        className="relative flex-1 overflow-y-auto"
        style={{ background: 'var(--bg-surface)' }}
      >
        <div
          className="sticky top-0 z-10 grid h-8.5 grid-cols-[44px_minmax(200px,2.2fr)_110px_68px_138px] items-center border-b px-4 text-[11px] font-medium backdrop-blur-md"
          style={{
            background: 'color-mix(in srgb, var(--bg-canvas) 93%, transparent)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          <span>#</span>
          <span>曲目 / 艺人</span>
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
            ），请在「音频引擎与设置」检查地址或 Bearer Token。
          </div>
        ) : visibleSongs.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            暂无曲目，点击上方「扫描目录」导入本地音频，或前往「插件发现」一键收入曲库。
          </div>
        ) : (
          <div
            className="relative w-full"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          >
            {rowVirtualizer.getVirtualItems().map((vRow) => {
              const song = visibleSongs[vRow.index]
              if (!song) return null
              const active = song.id === currentSongId
              const hasLyrics =
                song.lyrics_source_kind && song.lyrics_source_kind !== 'none'

              return (
                <div
                  key={song.id}
                  className="group absolute left-0 right-0 grid h-[44px] grid-cols-[44px_minmax(200px,2.2fr)_110px_68px_138px] items-center border-b px-4 transition hover:bg-[var(--bg-hover)]"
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
                      onClick={() => onEditTags(song.id)}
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
