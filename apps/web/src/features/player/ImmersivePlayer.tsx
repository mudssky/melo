import { useQuery } from '@tanstack/react-query'
import {
  ChevronDown,
  Disc3,
  ListMusic,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Tag,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import {
  type AudioEngineStatus,
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { findActiveLyricIndex, parseRawLrc } from '../../lib/lyrics'
import { useSkinStore } from '../theme/skinStore'
import { usePlayerStore } from './playerStore'

interface ImmersivePlayerProps {
  audioStatus?: AudioEngineStatus
  onEditTags: (songId: number) => void
  onToggleExclusive: () => void
}

/**
 * 居中对称沉浸式听音与滚动歌词页（参照定稿 QQ 音乐平衡双栏构图）：
 * - 顶部极简收起箭头 + 黑胶旋转态切换；
 * - 中央 `max-width: 960px` 严格对称双栏（左纯净 320px 大封面，右歌名/艺人 + 干净无时间戳滚动 LRC 歌词，悬浮显时间点按 Seek）；
 * - 底部完整沉浸播控、音质规格胶囊与当前播放列表入口。
 *
 * # 参数
 * - `audioStatus`：当前纯 Rust 音频引擎状态
 * - `onEditTags`：跳转到内嵌标签编辑器的回调
 * - `onToggleExclusive`：切换独占模式回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function ImmersivePlayer({
  audioStatus,
  onEditTags,
  onToggleExclusive,
}: ImmersivePlayerProps) {
  const open = usePlayerStore((s) => s.immersiveOpen)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const playlistLabel = usePlayerStore((s) => s.playlistLabel)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const repeatMode = usePlayerStore((s) => s.repeatMode)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const cycleRepeatMode = usePlayerStore((s) => s.cycleRepeatMode)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const setPlaylistDrawerOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)

  const vinylCover = useSkinStore((s) => s.vinylCover)
  const toggleVinylCover = useSkinStore((s) => s.toggleVinylCover)
  const [imgFailedId, setImgFailedId] = useState<number | null>(null)
  const activeLineRef = useRef<HTMLButtonElement | null>(null)

  const current =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  const { data: lyricsData } = useQuery({
    queryKey: ['song-lyrics', current?.id],
    enabled: open && current != null,
    queryFn: async () => {
      if (!current) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}/lyrics', {
        params: { path: { id: current.id } },
      })
      return unwrapApiData(resp)
    },
  })

  const timedLines = useMemo(() => {
    if (!lyricsData) return []
    if (lyricsData.timed && lyricsData.timed.length > 0) {
      return lyricsData.timed.map((line) => ({
        timestampSeconds: line.timestamp_seconds,
        text: line.text,
      }))
    }
    return parseRawLrc(lyricsData.plain ?? lyricsData.lyrics)
  }, [lyricsData])

  const activeLyricIdx = useMemo(
    () => findActiveLyricIndex(timedLines, positionSeconds),
    [timedLines, positionSeconds],
  )

  useEffect(() => {
    if (!open || activeLyricIdx < 0) return
    activeLineRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
    })
  }, [open, activeLyricIdx])

  if (!open) return null

  const maxDuration = Math.max(
    1,
    durationSeconds || current?.durationSeconds || 0,
  )
  const specLabel =
    outputTarget === 'browser'
      ? 'Web Lossless Stream'
      : audioStatus?.exclusive_mode
        ? 'Pure Rust · Exclusive'
        : 'Pure Rust · Shared'

  return (
    <section
      className="fixed inset-0 z-50 grid grid-rows-[58px_1fr_96px] text-[#f3f6f9]"
      style={{
        background:
          'radial-gradient(circle at 28% 36%, rgba(44, 134, 178, 0.36), transparent 54%), radial-gradient(circle at 74% 62%, rgba(31, 98, 92, 0.30), transparent 54%), linear-gradient(180deg, #10202d 0%, #19242c 54%, #1d1e21 100%)',
      }}
      aria-label="沉浸歌词播放页"
    >
      {/* Top Minimal Header */}
      <div className="flex items-center justify-between px-7">
        <button
          type="button"
          onClick={() => setImmersiveOpen(false)}
          className="inline-flex items-center gap-1 rounded-md border border-white/15 bg-white/5 px-3 py-1.5 text-xs text-white/90 hover:bg-white/15"
        >
          <ChevronDown className="h-4 w-4" />
          <span>收起 (Esc)</span>
        </button>

        <button
          type="button"
          onClick={toggleVinylCover}
          className="inline-flex items-center gap-1.5 rounded-md border border-white/15 bg-white/5 px-3 py-1.5 text-xs text-white/90 hover:bg-white/15"
        >
          <Disc3 className="h-3.5 w-3.5" />
          <span>{vinylCover ? '切回方角封面' : '切换黑胶态'}</span>
        </button>
      </div>

      {/* Centered Balanced Two-Column Stage */}
      <div className="flex min-h-0 items-center justify-center px-8">
        <div className="grid w-full max-w-[960px] grid-cols-1 items-center gap-10 md:grid-cols-[330px_minmax(340px,1fr)] md:gap-16">
          {/* Left: Clean Large Album Cover */}
          <div className="flex flex-col items-center">
            <div
              className={`relative flex h-64 w-64 items-center justify-center overflow-hidden border border-white/15 shadow-2xl transition-[border-radius] duration-300 md:h-[320px] md:w-[320px] ${
                vinylCover
                  ? `rounded-full vinyl-spin ${isPlaying ? '' : 'vinyl-spin-paused'}`
                  : 'rounded-xl'
              }`}
              style={{
                background: coverFallbackGradient(current?.title ?? 'Melo'),
              }}
            >
              {current && imgFailedId !== current.id ? (
                <img
                  src={buildSongArtworkUrl(current.id, 'full')}
                  alt={current.title}
                  onError={() => setImgFailedId(current.id)}
                  className="h-full w-full object-cover"
                />
              ) : (
                <span className="text-4xl font-bold text-white/85">
                  {(current?.title ?? 'M').slice(0, 2)}
                </span>
              )}
              {vinylCover && (
                <span className="pointer-events-none absolute h-12 w-12 rounded-full border-4 border-white/30 bg-[#14171c]" />
              )}
            </div>
          </div>

          {/* Right: Track Title + Clean Scrolling Synced Lyrics */}
          <div className="flex h-[420px] max-h-[60vh] min-w-0 flex-col">
            <div className="shrink-0 pb-4">
              <h2 className="truncate text-2xl font-semibold text-white">
                {current?.title ?? '未选择曲目'}
              </h2>
              <p className="mt-1 truncate text-sm text-white/60">
                {current
                  ? `${current.artist || '未知艺人'}${current.album ? ` · ${current.album}` : ''}`
                  : '从曲库或歌单点击任意曲目开始播放'}
              </p>
            </div>

            <div className="lyrics-mask flex-1 space-y-4 overflow-y-auto py-3">
              {timedLines.length > 0 ? (
                timedLines.map((line, idx) => {
                  const active = idx === activeLyricIdx
                  return (
                    <button
                      key={`${line.timestampSeconds}-${line.text}`}
                      ref={active ? activeLineRef : null}
                      type="button"
                      onClick={() => seekTo(line.timestampSeconds)}
                      className={`group flex w-full items-center justify-between gap-3 text-left transition ${
                        active
                          ? 'text-[21px] font-semibold text-[#79b8ff]'
                          : 'text-base text-white/45 hover:text-white/85'
                      }`}
                    >
                      <span>{line.text}</span>
                      <span className="font-mono-num shrink-0 text-[11px] text-white/65 opacity-0 transition group-hover:opacity-100">
                        ▶ {formatDuration(line.timestampSeconds)}
                      </span>
                    </button>
                  )
                })
              ) : lyricsData?.plain ? (
                <div className="space-y-2.5 text-[15px] leading-relaxed whitespace-pre-wrap text-white/75">
                  {lyricsData.plain}
                </div>
              ) : (
                <div className="py-12 text-sm text-white/45">
                  当前曲目暂无内嵌歌词，可点击下方「编辑内嵌标签」或前往插件中心搜歌词写回音频本体。
                </div>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* Bottom Full Immersive Transport Bar */}
      <div className="grid grid-cols-1 items-center gap-4 px-8 pb-4 md:grid-cols-[1fr_1.6fr_1fr]">
        <div className="hidden min-w-0 flex-col gap-1.5 md:flex">
          <div className="truncate text-[13px] font-medium text-white">
            {current
              ? `${current.title} - ${current.artist || '未知艺人'}`
              : 'Melo v2'}
          </div>
          <div className="flex items-center gap-2">
            {current && (
              <button
                type="button"
                onClick={() => {
                  setImmersiveOpen(false)
                  onEditTags(current.id)
                }}
                className="inline-flex items-center gap-1 rounded border border-white/15 bg-white/5 px-2 py-0.5 text-[11px] text-white/80 hover:bg-white/15"
              >
                <Tag className="h-3 w-3" />
                编辑内嵌标签
              </button>
            )}
            <span className="truncate text-[11px] text-white/50">
              来自「{playlistLabel}」
            </span>
          </div>
        </div>

        <div className="flex flex-col items-center gap-2">
          <div className="flex items-center gap-4">
            <button
              type="button"
              onClick={cycleRepeatMode}
              className="rounded p-1.5 text-white/75 hover:bg-white/10"
              aria-label="切换循环模式"
            >
              {repeatMode === 'one' ? (
                <Repeat1 className="h-4 w-4 text-[#79b8ff]" />
              ) : repeatMode === 'shuffle' ? (
                <Shuffle className="h-4 w-4 text-[#79b8ff]" />
              ) : (
                <Repeat className="h-4 w-4" />
              )}
            </button>
            <button
              type="button"
              onClick={stepPrev}
              className="rounded p-1.5 text-white/85 hover:bg-white/10"
              aria-label="上一首"
            >
              <SkipBack className="h-5 w-5" />
            </button>
            <button
              type="button"
              onClick={togglePlay}
              className="flex h-10 w-10 items-center justify-center rounded-full bg-[#4e8df5] text-white shadow-lg transition hover:brightness-110"
              aria-label={isPlaying ? '暂停' : '播放'}
            >
              {isPlaying ? (
                <Pause className="h-5 w-5" />
              ) : (
                <Play className="h-5 w-5 translate-x-0.5" />
              )}
            </button>
            <button
              type="button"
              onClick={() => stepNext(false)}
              className="rounded p-1.5 text-white/85 hover:bg-white/10"
              aria-label="下一首"
            >
              <SkipForward className="h-5 w-5" />
            </button>
          </div>

          <div className="flex w-full max-w-[480px] items-center gap-2">
            <span className="font-mono-num text-[11px] text-white/60">
              {formatDuration(positionSeconds)}
            </span>
            <input
              type="range"
              min={0}
              max={maxDuration}
              value={Math.min(positionSeconds, maxDuration)}
              onChange={(e) => seekTo(Number(e.target.value))}
              className="h-1 flex-1 cursor-pointer accent-[#4e8df5]"
              aria-label="沉浸页进度"
            />
            <span className="font-mono-num text-[11px] text-white/60">
              {formatDuration(durationSeconds || current?.durationSeconds)}
            </span>
          </div>
        </div>

        <div className="hidden items-center justify-end gap-2.5 md:flex">
          <button
            type="button"
            onClick={onToggleExclusive}
            className="font-mono-num rounded border border-[#3cc89b]/45 bg-[#3cc89b]/15 px-2.5 py-1 text-[11px] text-[#6ce5bc]"
          >
            {specLabel}
          </button>
          <button
            type="button"
            onClick={() => {
              setImmersiveOpen(false)
              setPlaylistDrawerOpen(true)
            }}
            className="inline-flex items-center gap-1 rounded border border-white/15 bg-white/5 px-2.5 py-1 text-xs text-white/85 hover:bg-white/15"
          >
            <ListMusic className="h-3.5 w-3.5" />
            <span>列表</span>
          </button>
        </div>
      </div>
    </section>
  )
}
