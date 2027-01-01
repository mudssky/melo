import { useMutation, useQueryClient } from '@tanstack/react-query'
import {
  ChevronLeft,
  Heart,
  ListMusic,
  Lock,
  Maximize2,
  Music2,
  Pause,
  Play,
  SkipBack,
  SkipForward,
  Subtitles,
  Unlock,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import {
  attachDesktopDragRegion,
  exitDesktopMiniMode,
  quitDesktopApp,
  setDesktopMiniEdgeHidden,
  setDesktopMiniPlaylistExpanded,
  snapDesktopMiniWindow,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { parseRichLyrics } from '../../lib/lyrics'
import { useLyricsOverlayControl } from './desktopLyricsControl'
import { resolveFloatingLyricPair } from './FloatingLyricsSurface'
import { usePlayerStore } from './playerStore'
import { useSongLyrics } from './useSongLyrics'

const RING_RADIUS = 24
const RING_CIRCUMFERENCE = 2 * Math.PI * RING_RADIUS
const MINI_EDGE_HIDE_DELAY_MS = 360
const MINI_EDGE_SLIDE_OUT_MS = 180

/**
 * 计算圆形封面外圈播放进度环的 SVG `strokeDashoffset`。
 *
 * # 参数
 * - `positionSeconds`：当前播放秒数
 * - `durationSeconds`：曲目总时长秒数
 *
 * # 返回值
 * - `number`：对应的 `strokeDashoffset` 数值
 */
export function computeMiniRingOffset(
  positionSeconds: number,
  durationSeconds: number,
): number {
  if (!Number.isFinite(durationSeconds) || durationSeconds <= 0) {
    return RING_CIRCUMFERENCE
  }
  const ratio = Math.max(0, Math.min(1, positionSeconds / durationSeconds))
  return RING_CIRCUMFERENCE * (1 - ratio)
}

/**
 * 桌面端单 WebView 悬浮迷你胶囊播放组件（默认 `340×68`，展开播放列表时原地撑高至 `340×360`）：
 * - 左侧圆形专辑封面微探出胶囊边缘，外圈环绕实时播放进度环，双击封面一键还原主窗；
 * - 静默态右侧展示单行实时滚动歌词（无歌词优雅回退「曲名 · 艺人」）；
 * - 鼠标悬浮平滑淡入快捷控制条（红心收藏 / 上一首 / 播停 / 下一首 / 播放列表 / 桌面歌词开关与解锁 / 还原主窗 / 关闭）；
 * - 空白区域绑定 `data-tauri-drag-region` 支持原生拖拽与边缘磁吸。
 *
 * # 参数
 * - `onRestore`：可选还原主窗口回调（单测或非桌面预览用）
 *
 * # 返回值
 * - `JSX.Element`
 */
export function MiniPlayer({ onRestore }: { onRestore?: () => void }) {
  const queryClient = useQueryClient()
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const selectIndex = usePlayerStore((s) => s.selectIndex)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const patchTrackPreference = usePlayerStore((s) => s.patchTrackPreference)

  const playlistExpanded = useDesktopOfflineStore((s) => s.miniPlaylistExpanded)
  const miniDockedRight = useDesktopOfflineStore((s) => s.miniDockedRight)
  const miniEdgeHidden = useDesktopOfflineStore((s) => s.miniEdgeHidden)
  const setMiniModeState = useDesktopOfflineStore((s) => s.setMiniModeState)
  const lyricsControl = useLyricsOverlayControl()

  const [hovered, setHovered] = useState(false)
  const [slidingOut, setSlidingOut] = useState(false)
  const [failedArtworkSongId, setFailedArtworkSongId] = useState<number | null>(
    null,
  )
  const hideDelayTimerRef = useRef<number | null>(null)
  const slideCommitTimerRef = useRef<number | null>(null)
  const capsuleRef = useRef<HTMLDivElement | null>(null)

  const clearEdgeHideTimers = useCallback(() => {
    if (hideDelayTimerRef.current != null) {
      window.clearTimeout(hideDelayTimerRef.current)
      hideDelayTimerRef.current = null
    }
    if (slideCommitTimerRef.current != null) {
      window.clearTimeout(slideCommitTimerRef.current)
      slideCommitTimerRef.current = null
    }
  }, [])

  // 挂载迷你胶囊时强制开启透明窗口画布，避免圆角外露出 var(--bg-canvas) 矩形底色
  useEffect(() => {
    document.documentElement.dataset.transparentWindow = 'true'
    return () => {
      clearEdgeHideTimers()
      delete document.documentElement.dataset.transparentWindow
    }
  }, [clearEdgeHideTimers])

  // 展开播放列表或拖离右边缘时立即取消自动隐藏倒计时
  useEffect(() => {
    if (!miniDockedRight || playlistExpanded) {
      clearEdgeHideTimers()
      setSlidingOut(false)
    }
  }, [clearEdgeHideTimers, miniDockedRight, playlistExpanded])

  // 为迷你胶囊非交互区域绑定原生窗口拖拽监听器（支持穿透文字区拖动）
  useEffect(() => {
    if (miniEdgeHidden) return
    return attachDesktopDragRegion(capsuleRef.current, {
      enabled: true,
      onDragStart: () => {
        clearEdgeHideTimers()
        setSlidingOut(false)
      },
    })
  }, [clearEdgeHideTimers, miniEdgeHidden])

  const handleRevealFromEdge = useCallback(() => {
    clearEdgeHideTimers()
    setSlidingOut(false)
    setHovered(true)
    if (miniEdgeHidden) {
      setMiniModeState(true, undefined, true, false)
      void setDesktopMiniEdgeHidden(false)
    }
  }, [clearEdgeHideTimers, miniEdgeHidden, setMiniModeState])

  const handleMouseEnterRoot = useCallback(() => {
    clearEdgeHideTimers()
    setSlidingOut(false)
    setHovered(true)
    if (miniEdgeHidden) {
      setMiniModeState(true, undefined, true, false)
      void setDesktopMiniEdgeHidden(false)
    }
  }, [clearEdgeHideTimers, miniEdgeHidden, setMiniModeState])

  const handleMouseLeaveRoot = useCallback(() => {
    setHovered(false)
    if (!miniDockedRight || miniEdgeHidden || playlistExpanded) {
      return
    }
    clearEdgeHideTimers()
    hideDelayTimerRef.current = window.setTimeout(() => {
      hideDelayTimerRef.current = null
      setSlidingOut(true)
      slideCommitTimerRef.current = window.setTimeout(() => {
        slideCommitTimerRef.current = null
        setSlidingOut(false)
        setMiniModeState(true, false, true, true)
        void setDesktopMiniEdgeHidden(true)
      }, MINI_EDGE_SLIDE_OUT_MS)
    }, MINI_EDGE_HIDE_DELAY_MS)
  }, [
    clearEdgeHideTimers,
    miniDockedRight,
    miniEdgeHidden,
    playlistExpanded,
    setMiniModeState,
  ])

  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  const currentSongId = currentTrack?.id ?? null
  const imgFailed =
    currentSongId != null && failedArtworkSongId === currentSongId

  // 拖拽结束松开鼠标后自动触发屏幕边缘磁吸并保存迷你坐标
  useEffect(() => {
    const onMouseUp = () => {
      void snapDesktopMiniWindow()
    }
    window.addEventListener('mouseup', onMouseUp)
    return () => window.removeEventListener('mouseup', onMouseUp)
  }, [])

  // 失焦时自动收起迷你播放列表，恢复 340×68 轻量胶囊
  useEffect(() => {
    if (!playlistExpanded) return
    const onBlur = () => {
      setMiniModeState(true, false)
      void setDesktopMiniPlaylistExpanded(false)
    }
    window.addEventListener('blur', onBlur)
    return () => window.removeEventListener('blur', onBlur)
  }, [playlistExpanded, setMiniModeState])

  const { data: lyricsData } = useSongLyrics(currentSongId)

  const parsedLines = useMemo(
    () => parseRichLyrics(lyricsData?.raw ?? ''),
    [lyricsData?.raw],
  )
  const resolvedLyrics = useMemo(
    () =>
      resolveFloatingLyricPair(
        parsedLines,
        lyricsData?.raw,
        positionSeconds,
        currentTrack?.title,
        currentTrack?.artist,
      ),
    [
      currentTrack?.artist,
      currentTrack?.title,
      lyricsData?.raw,
      parsedLines,
      positionSeconds,
    ],
  )

  const favoriteMutation = useMutation({
    mutationFn: async (song: { id: number; nextFav: boolean }) => {
      const api = createApiClient()
      const resp = await api.PATCH('/api/library/songs/{id}/preference', {
        params: { path: { id: song.id } },
        body: { is_favorite: song.nextFav },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      patchTrackPreference(res.song_id, { isFavorite: res.is_favorite })
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
    },
  })

  const handleRestoreMain = () => {
    if (onRestore) {
      onRestore()
      return
    }
    setMiniModeState(false, false)
    void exitDesktopMiniMode()
  }

  const handleTogglePlaylist = () => {
    const next = !playlistExpanded
    setMiniModeState(true, next)
    void setDesktopMiniPlaylistExpanded(next)
  }

  const maxDuration =
    durationSeconds > 0 ? durationSeconds : (currentTrack?.durationSeconds ?? 0)
  const clampedPosition =
    maxDuration > 0
      ? Math.max(0, Math.min(maxDuration, positionSeconds))
      : Math.max(0, positionSeconds)
  const progressPercent =
    maxDuration > 0 ? (clampedPosition / maxDuration) * 100 : 0
  const ringOffset = computeMiniRingOffset(clampedPosition, maxDuration)
  const showControls = hovered || playlistExpanded

  if (miniEdgeHidden) {
    return (
      <section
        aria-label="悬浮迷你播放器（右侧隐藏呼出条）"
        className="flex h-screen w-screen items-center justify-end overflow-hidden bg-transparent select-none"
        onMouseEnter={handleRevealFromEdge}
      >
        <button
          type="button"
          onClick={handleRevealFromEdge}
          title="移入或点击呼出迷你播放器"
          aria-label="呼出迷你播放器"
          className="flex h-[56px] w-full cursor-pointer flex-col items-center justify-center gap-1 rounded-l-2xl border-y border-l transition-colors hover:brightness-110"
          style={{
            background:
              'color-mix(in srgb, var(--bg-surface) 92%, transparent)',
            borderColor: 'var(--border-strong)',
            color: 'var(--text-secondary)',
          }}
        >
          <span
            aria-hidden="true"
            className={`h-4 w-1 rounded-full ${isPlaying ? 'animate-pulse' : ''}`}
            style={{
              background: isPlaying
                ? 'var(--accent-primary)'
                : 'var(--text-muted)',
            }}
          />
          <ChevronLeft className="h-3 w-3 opacity-80" />
        </button>
      </section>
    )
  }

  return (
    <section
      aria-label="悬浮迷你播放器"
      className="flex h-screen w-screen flex-col overflow-hidden bg-transparent select-none"
      onMouseEnter={handleMouseEnterRoot}
      onMouseLeave={handleMouseLeaveRoot}
    >
      {/* Top Capsule (340 x 68) */}
      <div
        ref={capsuleRef}
        data-tauri-drag-region
        className={`relative flex h-[68px] w-[340px] max-w-full shrink-0 cursor-grab items-center gap-2.5 rounded-full border px-2.5 backdrop-blur-xl transition-all duration-200 ease-out active:cursor-grabbing ${
          slidingOut
            ? 'translate-x-[calc(100%-18px)] opacity-85'
            : 'translate-x-0 opacity-100'
        }`}
        style={{
          background: 'color-mix(in srgb, var(--bg-surface) 94%, transparent)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-primary)',
        }}
      >
        {/* Left Circular Artwork + Live Progress Ring (Double-click restores main window) */}
        <button
          type="button"
          onDoubleClick={handleRestoreMain}
          title="双击封面还原主窗口"
          aria-label="双击封面还原主窗口"
          className="relative flex h-[54px] w-[54px] shrink-0 items-center justify-center rounded-full"
        >
          <svg
            className="pointer-events-none absolute inset-0 -rotate-90"
            width="54"
            height="54"
            viewBox="0 0 54 54"
            aria-hidden="true"
          >
            <circle
              cx="27"
              cy="27"
              r={RING_RADIUS}
              fill="none"
              stroke="var(--border-subtle)"
              strokeWidth="2.5"
            />
            <circle
              cx="27"
              cy="27"
              r={RING_RADIUS}
              fill="none"
              stroke="var(--accent-primary)"
              strokeWidth="2.5"
              strokeLinecap="round"
              strokeDasharray={RING_CIRCUMFERENCE}
              strokeDashoffset={ringOffset}
            />
          </svg>
          <div
            className="flex h-[44px] w-[44px] items-center justify-center overflow-hidden rounded-full"
            style={{ background: 'var(--bg-elevated)' }}
          >
            {currentTrack && !imgFailed ? (
              <img
                src={buildSongArtworkUrl(currentTrack.id)}
                alt={currentTrack.title}
                onError={() => setFailedArtworkSongId(currentTrack.id)}
                className={`h-full w-full object-cover ${isPlaying ? 'animate-[spin_18s_linear_infinite]' : ''}`}
              />
            ) : (
              <Music2
                className="h-5 w-5"
                style={{ color: 'var(--text-muted)' }}
              />
            )}
          </div>
        </button>

        {/* Right Side: Idle Single-Line Lyrics vs Hover Transport Controls */}
        <div
          data-tauri-drag-region
          className="relative flex min-w-0 flex-1 items-center"
        >
          {!showControls ? (
            <div data-tauri-drag-region className="min-w-0 flex-1 pr-2">
              <div className="truncate text-xs font-medium">
                {resolvedLyrics.primary ||
                  (currentTrack
                    ? `${currentTrack.title} · ${currentTrack.artist}`
                    : 'Melo · 等待播放')}
              </div>
              <div
                className="mt-0.5 truncate text-[10px]"
                style={{ color: 'var(--text-muted)' }}
              >
                {currentTrack
                  ? `${currentTrack.title} · ${currentTrack.artist}`
                  : '悬浮显示快捷播控'}
              </div>
            </div>
          ) : (
            <div className="flex w-full items-center justify-between gap-0.5 pr-1">
              <button
                type="button"
                disabled={!currentTrack}
                onClick={() => {
                  if (!currentTrack) return
                  favoriteMutation.mutate({
                    id: currentTrack.id,
                    nextFav: !currentTrack.isFavorite,
                  })
                }}
                aria-label="喜欢"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)] disabled:opacity-40"
                style={{
                  color: currentTrack?.isFavorite
                    ? '#e5486d'
                    : 'var(--text-secondary)',
                }}
              >
                <Heart
                  className="h-3.5 w-3.5"
                  fill={currentTrack?.isFavorite ? 'currentColor' : 'none'}
                />
              </button>
              <button
                type="button"
                onClick={stepPrev}
                aria-label="上一首"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
              >
                <SkipBack className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={togglePlay}
                aria-label={isPlaying ? '暂停' : '播放'}
                className="flex h-8 w-8 items-center justify-center rounded-full"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                {isPlaying ? (
                  <Pause className="h-3.5 w-3.5" />
                ) : (
                  <Play className="h-3.5 w-3.5 translate-x-0.5" />
                )}
              </button>
              <button
                type="button"
                onClick={() => stepNext(false)}
                aria-label="下一首"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
              >
                <SkipForward className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={handleTogglePlaylist}
                aria-label="播放列表"
                title="展开 / 收起播放列表"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
                style={{
                  color: playlistExpanded
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                <ListMusic className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={lyricsControl.toggleOpen}
                aria-label="桌面歌词"
                aria-pressed={lyricsControl.isOpen}
                title={lyricsControl.isOpen ? '关闭桌面歌词' : '开启桌面歌词'}
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
                style={{
                  color: lyricsControl.isOpen
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                <Subtitles className="h-3.5 w-3.5" />
              </button>
              {lyricsControl.isDesktop && lyricsControl.isOpen && (
                <button
                  type="button"
                  onClick={lyricsControl.toggleLocked}
                  aria-label={
                    lyricsControl.isLocked ? '解锁桌面歌词' : '锁定桌面歌词穿透'
                  }
                  aria-pressed={lyricsControl.isLocked}
                  title={
                    lyricsControl.isLocked ? '解锁桌面歌词' : '锁定桌面歌词穿透'
                  }
                  className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
                  style={{
                    color: lyricsControl.isLocked
                      ? '#f59e0b'
                      : 'var(--text-secondary)',
                  }}
                >
                  {lyricsControl.isLocked ? (
                    <Unlock className="h-3.5 w-3.5" />
                  ) : (
                    <Lock className="h-3.5 w-3.5" />
                  )}
                </button>
              )}
              <button
                type="button"
                onClick={handleRestoreMain}
                aria-label="还原主窗口"
                title="还原主窗口"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
              >
                <Maximize2 className="h-3.5 w-3.5" />
              </button>
              <button
                type="button"
                onClick={() => void quitDesktopApp()}
                aria-label="退出 Melo"
                title="退出 Melo"
                className="flex h-7 w-7 items-center justify-center rounded-full hover:bg-red-500/15 hover:text-red-500"
              >
                <X className="h-3.5 w-3.5" />
              </button>
            </div>
          )}
        </div>
        {/* Subtle bottom interactive progress bar inside capsule (supports seek across desktop-native/browser/remote) */}
        {currentTrack && maxDuration > 0 && (
          <div className="pointer-events-auto absolute right-7 bottom-1 left-[68px] flex items-center">
            <div
              className="relative h-1 w-full overflow-hidden rounded-full"
              style={{ background: 'var(--border-subtle)' }}
            >
              <div
                className="h-full rounded-full transition-[width] duration-150"
                style={{
                  width: `${progressPercent}%`,
                  background: 'var(--accent-primary)',
                }}
              />
            </div>
            <input
              type="range"
              min={0}
              max={maxDuration}
              step={0.5}
              value={clampedPosition}
              aria-label="迷你播放器进度"
              onChange={(e) => {
                const nextSec = Number(e.target.value)
                if (Number.isFinite(nextSec)) {
                  seekTo(nextSec)
                }
              }}
              className="absolute inset-0 h-3 -translate-y-1 w-full cursor-pointer opacity-0"
            />
          </div>
        )}
      </div>

      {/* In-Place Expanded Mini Playlist (340 x 284 below capsule) */}
      {playlistExpanded && (
        <div
          className="mt-1.5 flex min-h-0 flex-1 flex-col overflow-hidden rounded-2xl border shadow-xl backdrop-blur-xl"
          style={{
            background:
              'color-mix(in srgb, var(--bg-surface) 95%, transparent)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <div
            className="flex shrink-0 items-center justify-between border-b px-3 py-1.5 text-[11px]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            <span>当前播放列表（{tracks.length} 首）</span>
            <button
              type="button"
              onClick={handleTogglePlaylist}
              className="hover:underline"
            >
              收起
            </button>
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto p-1.5">
            {tracks.length === 0 ? (
              <div
                className="py-10 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                播放列表为空
              </div>
            ) : (
              tracks.map((track, idx) => {
                const active = idx === currentIndex
                return (
                  <button
                    key={track.id}
                    type="button"
                    onClick={() => selectIndex(idx)}
                    className="flex w-full items-center justify-between gap-2 rounded-lg px-2.5 py-1.5 text-left text-xs hover:bg-[var(--bg-hover)]"
                    style={{
                      background: active ? 'var(--accent-soft)' : undefined,
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-primary)',
                    }}
                  >
                    <span className="truncate font-medium">{track.title}</span>
                    <span
                      className="max-w-[96px] shrink-0 truncate text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {track.artist}
                    </span>
                  </button>
                )
              })
            )}
          </div>
        </div>
      )}
    </section>
  )
}
