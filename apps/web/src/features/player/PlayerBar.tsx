import { useQuery } from '@tanstack/react-query'
import {
  Gauge,
  ListMusic,
  Maximize2,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Speaker,
  Unlock,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import { useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  detectPreferredStreamFormat,
  fetchSystemStreamCapabilities,
  formatStreamQualityLabel,
} from '../../api/client'
import {
  MOTION_DURATION,
  MOTION_EASE,
  RangeSlider,
} from '../../components/MotionPrimitives'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from '../library/PreferenceControls'
import type { AudioPopoverAnchor } from './AudioStatusPopover'
import { useLyricsOverlayControl } from './desktopLyricsControl'
import { usePlayerStore } from './playerStore'
import { useSongArtworkRevision } from './useSongArtworkRevision'
import { VolumePopoverButton } from './VolumePopoverButton'

interface PlayerBarProps {
  /** 底部音频/音质浮窗当前是否打开。 */
  audioPopoverOpen?: boolean
  /** 点击音质/出声通道按钮切换浮窗回调（附带按钮锚点坐标以便底边尖角精准居中指向）。 */
  onToggleAudioPopover?: (anchor?: AudioPopoverAnchor) => void
}

/**
 * 底部固定播放控制栏（按 rem 等比缩放，100% 字号下桌面端 84px / 移动端 68px，兼容 90%–130% 全局字号缩放）：
 * 封面点击切入居中沉浸歌词页、播控、进度拖动、音质/通道浮窗入口与纯图标「播放列表」开关。
 *
 * # 参数
 * - `audioPopoverOpen`：音质与通道浮窗是否处于展开状态
 * - `onToggleAudioPopover`：点击音质/通道按钮回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlayerBar({
  audioPopoverOpen = false,
  onToggleAudioPopover,
}: PlayerBarProps) {
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  // 沉浸页全屏覆盖底栏时冻结隐藏进度订阅，避免 4Hz 双份 RangeSlider 与移动端细进度条 DOM 变异
  const livePositionSeconds = usePlayerStore((s) =>
    s.immersiveOpen ? null : s.positionSeconds,
  )
  const lastVisiblePositionRef = useRef(0)
  if (livePositionSeconds != null) {
    lastVisiblePositionRef.current = livePositionSeconds
  }
  const positionSeconds = livePositionSeconds ?? lastVisiblePositionRef.current
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const volume = usePlayerStore((s) => s.volume)
  const muted = usePlayerStore((s) => s.muted)
  const repeatMode = usePlayerStore((s) => s.repeatMode)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const playlistDrawerOpen = usePlayerStore((s) => s.playlistDrawerOpen)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const setVolume = usePlayerStore((s) => s.setVolume)
  const toggleMute = usePlayerStore((s) => s.toggleMute)
  const cycleRepeatMode = usePlayerStore((s) => s.cycleRepeatMode)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const setPlaylistDrawerOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)
  const lyricsControl = useLyricsOverlayControl()

  const [imgFailedKey, setImgFailedKey] = useState<string | null>(null)
  const [seekPreview, setSeekPreview] = useState<number | null>(null)
  const preferenceMutation = useSongPreferenceMutation()
  const { data: streamCaps } = useQuery({
    queryKey: ['system-stream-capabilities'],
    queryFn: fetchSystemStreamCapabilities,
    staleTime: 60_000,
  })
  const preferredFormat = detectPreferredStreamFormat()
  const activeQualityMeta = formatStreamQualityLabel(
    streamQuality,
    preferredFormat,
  )
  const transcodeFallback =
    outputTarget === 'browser' &&
    streamQuality !== 'original' &&
    streamCaps != null &&
    !streamCaps.transcode_available
  const current =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null
  const artworkRev = useSongArtworkRevision(current?.id)
  const artworkKey = current ? `${current.id}:${artworkRev}` : null
  const thumbUrl = current ? buildSongArtworkUrl(current.id, 'thumb') : null

  const maxDuration = Math.max(
    1,
    durationSeconds || current?.durationSeconds || 0,
  )

  const progressPercent = Math.max(
    0,
    Math.min(100, (positionSeconds / maxDuration) * 100),
  )

  return (
    <footer
      className="relative flex h-[4.25rem] shrink-0 items-center justify-between gap-2 border-t px-3 md:grid md:h-[5.25rem] md:grid-cols-[minmax(180px,1.1fr)_minmax(240px,1.5fr)_minmax(180px,1fr)] md:gap-4 md:px-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* 窄屏顶部细进度条（完整展示播放进度而不挤占移动端控件空间） */}
      <div
        aria-hidden="true"
        className="pointer-events-none absolute top-0 right-0 left-0 h-[2px] md:hidden"
        style={{ background: 'var(--border-subtle)' }}
      >
        <div
          className="h-full transition-[width] duration-200"
          style={{
            width: `${progressPercent}%`,
            background: 'var(--accent-primary)',
          }}
        />
      </div>

      {/* Left: Cover + Track Info（切歌柔和过渡） */}
      <div className="flex min-w-0 flex-1 items-center gap-2.5 md:flex-none md:gap-3">
        <button
          type="button"
          onClick={() => setImmersiveOpen(true)}
          className="melo-pressable group relative flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-lg text-xs font-semibold text-white transition hover:scale-105 md:h-12 md:w-12"
          style={{
            background: coverFallbackGradient(current?.title ?? 'Melo'),
          }}
          title="点击进入沉浸歌词播放页 (L)"
          aria-label="打开沉浸歌词播放页"
        >
          <AnimatePresence mode="popLayout" initial={false}>
            <m.span
              key={current?.id ?? 'empty'}
              initial={{ opacity: 0, scale: 0.92 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 1.04 }}
              transition={{ duration: MOTION_DURATION.base, ease: MOTION_EASE }}
              className="absolute inset-0 flex items-center justify-center"
            >
              {current && thumbUrl && imgFailedKey !== artworkKey ? (
                <img
                  src={thumbUrl}
                  alt={current.title}
                  onError={() => {
                    if (artworkKey) setImgFailedKey(artworkKey)
                  }}
                  className="h-full w-full object-cover"
                />
              ) : (
                <span>{(current?.title ?? 'M').slice(0, 2)}</span>
              )}
            </m.span>
          </AnimatePresence>
          <span className="absolute inset-0 z-10 flex items-center justify-center bg-black/45 opacity-0 transition group-hover:opacity-100">
            <Maximize2 className="h-4 w-4 text-white" />
          </span>
        </button>

        <div className="min-w-0 flex-1 overflow-hidden">
          <div className="flex items-center gap-1.5">
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={`title-${current?.id ?? 'empty'}`}
                initial={{ opacity: 0, y: 4 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -4 }}
                transition={{
                  duration: MOTION_DURATION.fast,
                  ease: MOTION_EASE,
                }}
                className="truncate font-medium"
              >
                {current?.title ?? '未在播放 — 点击曲目开始聆听'}
              </m.span>
            </AnimatePresence>
            {current && (
              <FavoriteButton
                isFavorite={Boolean(current.isFavorite)}
                label={current.title}
                onToggle={() =>
                  preferenceMutation.mutate({
                    songId: current.id,
                    isFavorite: !current.isFavorite,
                  })
                }
              />
            )}
          </div>
          <div className="flex items-center gap-2">
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={`meta-${current?.id ?? outputTarget}`}
                initial={{ opacity: 0, y: 3 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: -3 }}
                transition={{
                  duration: MOTION_DURATION.fast,
                  ease: MOTION_EASE,
                }}
                className="truncate text-[11.5px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                {current
                  ? `${current.artist || '未知艺人'}${current.album ? ` · ${current.album}` : ''}`
                  : outputTarget === 'desktop-native'
                    ? '当前出声：本机原生引擎'
                    : outputTarget === 'browser'
                      ? '当前出声：浏览器音频'
                      : '当前出声：远端主机扬声器（遥控）'}
              </m.span>
            </AnimatePresence>
            {current && (
              <span className="hidden shrink-0 xl:inline-flex">
                <HalfStarRating
                  value={current.rating ?? 0}
                  ariaLabel={`${current.title} 评分`}
                  onChange={(nextRating) =>
                    preferenceMutation.mutate({
                      songId: current.id,
                      rating: nextRating,
                    })
                  }
                />
              </span>
            )}
          </div>
        </div>
      </div>

      {/* Center: Transport + Seek（桌面及平板宽屏展示完整三栏播控；pt-1 补偿 RangeSlider 下方热区使上下与中间视觉间距均衡） */}
      <div className="hidden flex-col items-center gap-1 pt-1 md:flex">
        <div className="flex items-center gap-2.5">
          <button
            type="button"
            onClick={cycleRepeatMode}
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
            style={{
              color:
                repeatMode === 'list'
                  ? 'var(--text-secondary)'
                  : 'var(--accent-primary)',
            }}
            title={
              repeatMode === 'list'
                ? '列表循环'
                : repeatMode === 'one'
                  ? '单曲循环'
                  : '随机播放'
            }
            aria-label="切换循环模式"
          >
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={repeatMode}
                initial={{ opacity: 0, scale: 0.72, rotate: -18 }}
                animate={{ opacity: 1, scale: 1, rotate: 0 }}
                exit={{ opacity: 0, scale: 0.72, rotate: 18 }}
                transition={{
                  duration: MOTION_DURATION.instant,
                  ease: MOTION_EASE,
                }}
                className="inline-flex items-center justify-center"
              >
                {repeatMode === 'one' ? (
                  <Repeat1 className="h-4 w-4" />
                ) : repeatMode === 'shuffle' ? (
                  <Shuffle className="h-4 w-4" />
                ) : (
                  <Repeat className="h-4 w-4" />
                )}
              </m.span>
            </AnimatePresence>
          </button>

          <button
            type="button"
            onClick={stepPrev}
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
            aria-label="上一首"
          >
            <SkipBack className="h-4 w-4" />
          </button>

          <button
            type="button"
            onClick={togglePlay}
            className="melo-pressable flex h-8 w-8 items-center justify-center rounded-full hover:opacity-90"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
            aria-label={isPlaying ? '暂停' : '播放'}
          >
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={isPlaying ? 'pause' : 'play'}
                initial={{ opacity: 0, scale: 0.72 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.72 }}
                transition={{
                  duration: MOTION_DURATION.instant,
                  ease: MOTION_EASE,
                }}
                className="inline-flex items-center justify-center"
              >
                {isPlaying ? (
                  <Pause className="h-4 w-4" />
                ) : (
                  <Play className="h-4 w-4 translate-x-0.5" />
                )}
              </m.span>
            </AnimatePresence>
          </button>

          <button
            type="button"
            onClick={() => stepNext(false)}
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full hover:bg-[var(--bg-hover)]"
            aria-label="下一首"
          >
            <SkipForward className="h-4 w-4" />
          </button>

          <VolumePopoverButton
            volume={volume}
            muted={muted}
            onChangeVolume={setVolume}
            onToggleMute={toggleMute}
            size="sm"
            surface="theme"
          />
        </div>

        <div className="flex w-full max-w-[500px] items-center gap-2">
          <span
            className="font-mono-num w-9 text-right text-[11px]"
            style={{
              color:
                seekPreview != null
                  ? 'var(--accent-primary)'
                  : 'var(--text-muted)',
            }}
          >
            {formatDuration(seekPreview ?? positionSeconds)}
          </span>
          <RangeSlider
            value={Math.min(positionSeconds, maxDuration)}
            max={maxDuration}
            commitOnRelease
            onCommit={seekTo}
            onDragChange={(dragging, preview) =>
              setSeekPreview(dragging ? preview : null)
            }
            formatTooltip={(v) => formatDuration(v)}
            ariaLabel="播放进度"
            className="flex-1"
          />
          <span
            className="font-mono-num w-9 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            {formatDuration(durationSeconds || current?.durationSeconds)}
          </span>
        </div>
      </div>

      {/* Right: Mobile Quick Transport + Compact Audio/Quality Popover Trigger + Floating Lyrics + Icon-Only Playlist + Volume */}
      <div className="flex shrink-0 items-center justify-end gap-1.5">
        {/* 窄屏快捷播控（避免三栏网格在手机屏被右侧裁切） */}
        <button
          type="button"
          onClick={togglePlay}
          className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full hover:opacity-90 md:hidden"
          style={{
            background: 'var(--text-primary)',
            color: 'var(--bg-surface)',
          }}
          aria-label={isPlaying ? '暂停' : '播放'}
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
          className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md hover:bg-[var(--bg-hover)] md:hidden"
          style={{ color: 'var(--text-secondary)' }}
          aria-label="下一首"
        >
          <SkipForward className="h-4 w-4" />
        </button>

        <button
          type="button"
          onClick={(e) => {
            const rect = e.currentTarget.getBoundingClientRect()
            onToggleAudioPopover?.({
              centerX: rect.left + rect.width / 2,
              top: rect.top,
            })
          }}
          aria-label="打开音质与出声通道设置"
          aria-expanded={audioPopoverOpen}
          title={
            outputTarget === 'browser'
              ? transcodeFallback
                ? '服务端未检测到 ffmpeg，已自动降级为原音质直出（点击切换音质或出声通道）'
                : `音质与通道：${activeQualityMeta.compact}（点击弹出选择）`
              : outputTarget === 'desktop-native'
                ? `本机原生引擎 · ${activeQualityMeta.compact}（点击查看声卡与音质）`
                : '当前出声：远端主机扬声器（点击查看独占或恢复本机原生播放）'
          }
          className="melo-pressable inline-flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded border px-1.5 text-[10.5px] font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
          style={{
            background: audioPopoverOpen ? 'var(--accent-soft)' : 'transparent',
            borderColor: audioPopoverOpen
              ? 'var(--accent-primary)'
              : transcodeFallback
                ? 'rgba(245, 158, 11, 0.55)'
                : 'var(--border-strong)',
            color: audioPopoverOpen
              ? 'var(--accent-primary)'
              : transcodeFallback
                ? '#d97706'
                : 'var(--text-secondary)',
          }}
        >
          {outputTarget === 'browser' ? (
            <>
              <Gauge className="h-3 w-3 shrink-0 sm:hidden" />
              <span className="hidden sm:inline">
                {activeQualityMeta.short}
              </span>
            </>
          ) : outputTarget === 'desktop-native' ? (
            <>
              <Speaker className="h-3 w-3 shrink-0 sm:hidden" />
              <span className="hidden sm:inline">
                {activeQualityMeta.short}
              </span>
            </>
          ) : (
            <>
              <Speaker className="h-3 w-3 shrink-0 sm:hidden" />
              <span className="hidden sm:inline">远端</span>
            </>
          )}
        </button>

        <button
          type="button"
          onClick={lyricsControl.toggleOpen}
          title={
            lyricsControl.isDesktop
              ? lyricsControl.isOpen
                ? lyricsControl.isLocked
                  ? '关闭桌面悬浮歌词（当前已锁定穿透）'
                  : '关闭桌面悬浮歌词'
                : '开启桌面悬浮歌词（独立透明穿透窗口）'
              : lyricsControl.isOpen
                ? '关闭独立悬浮歌词'
                : '开启独立悬浮歌词（支持拖拽与独立桌面小窗）'
          }
          aria-label={
            lyricsControl.isDesktop
              ? lyricsControl.isOpen
                ? '关闭桌面悬浮歌词'
                : '开启桌面悬浮歌词'
              : lyricsControl.isOpen
                ? '关闭悬浮歌词'
                : '开启悬浮歌词'
          }
          aria-pressed={lyricsControl.isOpen}
          className="melo-pressable relative hidden h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--bg-hover)] hover:text-[var(--accent-primary)] sm:inline-flex"
          style={{
            background: lyricsControl.isOpen ? 'var(--accent-soft)' : undefined,
            color: lyricsControl.isOpen
              ? 'var(--accent-primary)'
              : 'var(--text-secondary)',
          }}
        >
          <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current text-[11px] font-medium leading-none">
            词
          </span>
          {lyricsControl.isDesktop &&
            lyricsControl.isOpen &&
            lyricsControl.isLocked && (
              <span
                aria-hidden="true"
                className="absolute top-0.5 right-0.5 h-2 w-2 rounded-full bg-amber-400"
              />
            )}
        </button>

        {lyricsControl.isDesktop &&
          lyricsControl.isOpen &&
          lyricsControl.isLocked && (
            <button
              type="button"
              onClick={() => lyricsControl.setLocked(false)}
              title="桌面歌词已锁定穿透 · 点击一键解锁"
              aria-label="一键解锁桌面歌词穿透"
              className="melo-pressable hidden h-8 w-8 shrink-0 items-center justify-center rounded-full text-amber-500 transition hover:bg-amber-500/15 sm:inline-flex"
            >
              <Unlock className="h-3.5 w-3.5" />
            </button>
          )}

        <button
          type="button"
          onClick={() => setPlaylistDrawerOpen(!playlistDrawerOpen)}
          className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--bg-hover)] hover:text-[var(--accent-primary)]"
          style={{
            background: playlistDrawerOpen ? 'var(--accent-soft)' : undefined,
            color: playlistDrawerOpen
              ? 'var(--accent-primary)'
              : 'var(--text-secondary)',
          }}
          title={`播放列表（当前 ${tracks.length} 首）`}
          aria-label="打开当前播放列表"
          aria-pressed={playlistDrawerOpen}
        >
          <ListMusic className="h-[18px] w-[18px]" />
        </button>
      </div>
    </footer>
  )
}
