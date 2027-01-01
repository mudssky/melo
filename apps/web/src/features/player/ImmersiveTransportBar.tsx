import {
  Gauge,
  ListMusic,
  Palette,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Sparkles,
  Speaker,
  Tag,
  Unlock,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import { useState } from 'react'
import {
  type AudioEngineStatus,
  detectPreferredStreamFormat,
  formatStreamQualityLabel,
  type StreamQuality,
} from '../../api/client'
import {
  MOTION_DURATION,
  MOTION_EASE,
  RangeSlider,
} from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import type { AudioPopoverAnchor } from './AudioStatusPopover'
import type { CoverPalette } from './coverPalette'
import type { OutputTarget, PlayableTrack, RepeatMode } from './playerStore'
import type { ImmersiveTheme } from './resolveImmersiveTheme'
import { VolumePopoverButton } from './VolumePopoverButton'

interface ImmersiveTransportBarProps {
  current: PlayableTrack | null
  playlistLabel: string
  tracksCount: number
  isPlaying: boolean
  positionSeconds: number
  durationSeconds: number
  maxDuration: number
  repeatMode: RepeatMode
  outputTarget: OutputTarget
  streamQuality: StreamQuality
  volume: number
  muted: boolean
  audioStatus?: AudioEngineStatus
  audioPopoverOpen: boolean
  skinDrawerOpen: boolean
  floatingLyricsOpen: boolean
  isDesktopLyricsMode?: boolean
  desktopLyricsLocked?: boolean
  playlistDrawerOpen: boolean
  hasDanmaku?: boolean
  danmakuEnabled?: boolean
  hasMv?: boolean
  mvMode?: boolean
  palette: CoverPalette
  theme: ImmersiveTheme
  onEditCurrentTags: () => void
  onScrapeCurrent?: () => void
  onCycleRepeatMode: () => void
  onStepPrev: () => void
  onTogglePlay: () => void
  onStepNext: () => void
  onSeekTo: (seconds: number) => void
  onChangeVolume: (volume: number) => void
  onToggleMute: () => void
  onOpenSkinDrawer: () => void
  onToggleAudioPopover?: (anchor?: AudioPopoverAnchor) => void
  onToggleFloatingLyrics: () => void
  onUnlockDesktopLyrics?: () => void
  onToggleDanmaku?: () => void
  onToggleMvMode?: () => void
  onTogglePlaylistDrawer: () => void
}

/**
 * 沉浸播放页底部完整播控栏：
 * - 左侧展示曲目信息、标签编辑入口与来源歌单；
 * - 中央提供 5 键播控（循环模式/上一首/播放暂停/下一首/音量浮窗）、窄屏快捷入口与完整进度条；
 * - 右侧提供换肤频谱抽屉、音质/出声通道切换、独立悬浮歌词与当前播放列表开关。
 */
export function ImmersiveTransportBar({
  current,
  playlistLabel,
  tracksCount,
  isPlaying,
  positionSeconds,
  durationSeconds,
  maxDuration,
  repeatMode,
  outputTarget,
  streamQuality,
  volume,
  muted,
  audioStatus,
  audioPopoverOpen,
  skinDrawerOpen,
  floatingLyricsOpen,
  isDesktopLyricsMode = false,
  desktopLyricsLocked = false,
  playlistDrawerOpen,
  hasDanmaku = false,
  danmakuEnabled = false,
  hasMv = false,
  mvMode = false,
  palette,
  theme,
  onEditCurrentTags,
  onScrapeCurrent,
  onCycleRepeatMode,
  onStepPrev,
  onTogglePlay,
  onStepNext,
  onSeekTo,
  onChangeVolume,
  onToggleMute,
  onOpenSkinDrawer,
  onToggleAudioPopover,
  onToggleFloatingLyrics,
  onUnlockDesktopLyrics,
  onToggleDanmaku,
  onToggleMvMode,
  onTogglePlaylistDrawer,
}: ImmersiveTransportBarProps) {
  const [seekPreview, setSeekPreview] = useState<number | null>(null)
  const activeQualityMeta = formatStreamQualityLabel(
    streamQuality,
    detectPreferredStreamFormat(),
  )
  const {
    activeSkinMeta,
    isLightSurface,
    accentColor,
    accentSoftColor,
    fgPrimary,
    fgSecondary,
    fgMuted,
    subtleLineColor,
    controlTone,
  } = theme

  return (
    <m.div
      initial={{ opacity: 0, y: 14 }}
      animate={{ opacity: 1, y: 0 }}
      transition={{ duration: 0.26, delay: 0.06, ease: MOTION_EASE }}
      className="relative z-10 grid grid-cols-1 items-center gap-4 px-8 py-2 md:grid-cols-[1fr_1.6fr_1fr]"
    >
      <div className="hidden min-w-0 flex-col gap-1 md:flex">
        <div
          className="truncate text-[13px] font-medium"
          style={{ color: fgPrimary }}
        >
          {current
            ? `${current.title} - ${current.artist || '未知艺人'}`
            : 'Melo v2'}
        </div>
        <div className="flex items-center gap-1.5">
          {current && (
            <button
              type="button"
              onClick={onEditCurrentTags}
              title="编辑歌曲信息、封面与歌词"
              className="melo-pressable -ml-1.5 inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full px-1.5 py-0.5 text-[11px] transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: fgSecondary }}
            >
              <Tag className="h-3 w-3 shrink-0" />
              <span>编辑信息</span>
            </button>
          )}
          {current && onScrapeCurrent && (
            <button
              type="button"
              onClick={onScrapeCurrent}
              title="在线聚合刮削当前曲目的歌词、封面与标签"
              className="melo-pressable inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full px-1.5 py-0.5 text-[11px] transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: fgSecondary }}
            >
              <Sparkles className="h-3 w-3 shrink-0" />
              <span>在线刮削</span>
            </button>
          )}
          <span className="truncate text-[11px]" style={{ color: fgMuted }}>
            来自「{playlistLabel}」
          </span>
        </div>
      </div>

      <div className="flex flex-col items-center gap-1.5 pt-1">
        <div className="flex items-center gap-2.5 sm:gap-3">
          <button
            type="button"
            onClick={onCycleRepeatMode}
            title={
              repeatMode === 'list'
                ? '列表循环'
                : repeatMode === 'one'
                  ? '单曲循环'
                  : '随机播放'
            }
            className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{
              color: repeatMode === 'list' ? fgSecondary : accentColor,
              background: repeatMode === 'list' ? undefined : accentSoftColor,
            }}
            aria-label="切换循环模式"
          >
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={repeatMode}
                initial={{ opacity: 0, scale: 0.72, rotate: -20 }}
                animate={{ opacity: 1, scale: 1, rotate: 0 }}
                exit={{ opacity: 0, scale: 0.72, rotate: 20 }}
                transition={{
                  duration: MOTION_DURATION.instant,
                  ease: MOTION_EASE,
                }}
                className="inline-flex items-center justify-center"
              >
                {repeatMode === 'one' ? (
                  <Repeat1 className="h-[18px] w-[18px]" />
                ) : repeatMode === 'shuffle' ? (
                  <Shuffle className="h-[18px] w-[18px]" />
                ) : (
                  <Repeat className="h-[18px] w-[18px]" />
                )}
              </m.span>
            </AnimatePresence>
          </button>
          <button
            type="button"
            onClick={onStepPrev}
            className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{ color: fgPrimary }}
            aria-label="上一首"
          >
            <SkipBack className="h-[19px] w-[19px]" />
          </button>
          <button
            type="button"
            onClick={onTogglePlay}
            className="melo-pressable flex h-10 w-10 items-center justify-center rounded-full text-white transition hover:brightness-110"
            style={{
              background: accentColor,
              boxShadow: isPlaying
                ? `0 8px 22px -4px ${accentColor}`
                : `0 4px 12px -4px ${accentColor}99`,
            }}
            aria-label={isPlaying ? '暂停' : '播放'}
          >
            <AnimatePresence mode="wait" initial={false}>
              <m.span
                key={isPlaying ? 'pause' : 'play'}
                initial={{ opacity: 0, scale: 0.7 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.7 }}
                transition={{
                  duration: MOTION_DURATION.instant,
                  ease: MOTION_EASE,
                }}
                className="inline-flex items-center justify-center"
              >
                {isPlaying ? (
                  <Pause className="h-[18px] w-[18px]" />
                ) : (
                  <Play className="h-[18px] w-[18px] translate-x-0.5" />
                )}
              </m.span>
            </AnimatePresence>
          </button>
          <button
            type="button"
            onClick={onStepNext}
            className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{ color: fgPrimary }}
            aria-label="下一首"
          >
            <SkipForward className="h-[19px] w-[19px]" />
          </button>
          <VolumePopoverButton
            volume={volume}
            muted={muted}
            onChangeVolume={onChangeVolume}
            onToggleMute={onToggleMute}
            size="md"
            surface={isLightSurface ? 'light' : 'dark'}
            accentColor={accentColor}
            accentSoftColor={accentSoftColor}
            iconColor={fgSecondary}
            tintRgb={palette.primary}
          />
          {/* 窄屏沉浸页内联刮削、换肤、音质与播放列表入口 */}
          {current && onScrapeCurrent && (
            <button
              type="button"
              onClick={onScrapeCurrent}
              aria-label="在线刮削当前曲目"
              title="在线刮削歌词与封面"
              className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
              style={{ color: fgSecondary }}
            >
              <Sparkles className="h-4 w-4" />
            </button>
          )}
          <button
            type="button"
            onClick={onOpenSkinDrawer}
            aria-label="切换播放页皮肤"
            title={`当前皮肤：${activeSkinMeta.name}`}
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
            style={{
              color: skinDrawerOpen ? accentColor : fgSecondary,
              background: skinDrawerOpen ? accentSoftColor : undefined,
            }}
          >
            <Palette className="h-4 w-4" />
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
            title="音质与出声通道"
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
            style={{
              color: audioPopoverOpen ? accentColor : fgSecondary,
              background: audioPopoverOpen ? accentSoftColor : undefined,
            }}
          >
            {outputTarget === 'browser' ? (
              <Gauge className="h-4 w-4" />
            ) : (
              <Speaker className="h-4 w-4" />
            )}
          </button>
          {hasMv && onToggleMvMode && (
            <button
              type="button"
              onClick={onToggleMvMode}
              aria-label={mvMode ? '退出 MV 画面' : '切换 MV 画面'}
              aria-pressed={mvMode}
              title={mvMode ? '切回封面与歌词' : '播放伴随 MV 画面'}
              className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
              style={{
                color: mvMode ? accentColor : fgSecondary,
                background: mvMode ? accentSoftColor : undefined,
              }}
            >
              <span className="inline-flex h-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current px-0.5 text-[9px] font-semibold leading-none">
                MV
              </span>
            </button>
          )}
          {hasDanmaku && onToggleDanmaku && (
            <button
              type="button"
              onClick={onToggleDanmaku}
              aria-label={danmakuEnabled ? '关闭弹幕' : '开启弹幕'}
              aria-pressed={danmakuEnabled}
              title={danmakuEnabled ? '关闭弹幕' : '开启 B 站弹幕'}
              className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
              style={{
                color: danmakuEnabled ? accentColor : fgSecondary,
                background: danmakuEnabled ? accentSoftColor : undefined,
              }}
            >
              <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current text-[11px] font-medium leading-none">
                弹
              </span>
            </button>
          )}
          <button
            type="button"
            onClick={onTogglePlaylistDrawer}
            aria-label="打开当前播放列表"
            title={`播放列表（当前 ${tracksCount} 首）`}
            className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
            style={{
              color: playlistDrawerOpen ? accentColor : fgSecondary,
              background: playlistDrawerOpen ? accentSoftColor : undefined,
            }}
          >
            <ListMusic className="h-4 w-4" />
          </button>
        </div>

        <div className="flex w-full max-w-[480px] items-center gap-2">
          <span
            className="font-mono-num w-9 text-right text-[11px]"
            style={{ color: fgSecondary }}
          >
            {formatDuration(seekPreview ?? positionSeconds)}
          </span>
          <RangeSlider
            value={Math.min(positionSeconds, maxDuration)}
            max={maxDuration}
            commitOnRelease
            onCommit={onSeekTo}
            onDragChange={(dragging, preview) =>
              setSeekPreview(dragging ? preview : null)
            }
            formatTooltip={(v) => formatDuration(v)}
            tone={controlTone}
            accentColor={accentColor}
            ariaLabel="沉浸页进度"
            className="flex-1"
          />
          <span
            className="font-mono-num w-9 text-[11px]"
            style={{ color: fgMuted }}
          >
            {formatDuration(durationSeconds || current?.durationSeconds)}
          </span>
        </div>
      </div>

      <div className="hidden shrink-0 items-center justify-end gap-1.5 md:flex">
        <button
          type="button"
          onClick={onOpenSkinDrawer}
          title={`换肤与频谱（当前：${activeSkinMeta.name}）`}
          aria-label="切换播放页皮肤与频谱"
          aria-pressed={skinDrawerOpen}
          className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
          style={{
            color: skinDrawerOpen ? accentColor : fgSecondary,
            background: skinDrawerOpen ? accentSoftColor : undefined,
          }}
        >
          <Palette className="h-[18px] w-[18px]" />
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
              ? `音质与通道：${activeQualityMeta.compact}（点击弹出选择）`
              : outputTarget === 'desktop-native'
                ? `本机原生引擎 · ${audioStatus?.exclusive_mode ? '独占直出' : '共享重采样'}（点击查看）`
                : `远端主机扬声器 · ${audioStatus?.exclusive_mode ? '独占直出' : '共享重采样'}（点击查看）`
          }
          className="melo-pressable mx-0.5 inline-flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded border px-1.5 text-[10.5px] font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
          style={{
            background: audioPopoverOpen ? accentSoftColor : 'transparent',
            borderColor: audioPopoverOpen ? accentColor : subtleLineColor,
            color: audioPopoverOpen ? accentColor : fgSecondary,
          }}
        >
          {outputTarget === 'browser' ? (
            <span>{activeQualityMeta.short}</span>
          ) : outputTarget === 'desktop-native' ? (
            <span>
              {audioStatus?.exclusive_mode ? '独占' : activeQualityMeta.short}
            </span>
          ) : (
            <span>{audioStatus?.exclusive_mode ? '远端独占' : '远端'}</span>
          )}
        </button>

        {hasMv && onToggleMvMode && (
          <button
            type="button"
            onClick={onToggleMvMode}
            title={
              mvMode
                ? '切回封面与歌词视图'
                : '切换为伴随 MV 画面（与原轨音画同步）'
            }
            aria-label={mvMode ? '退出 MV 画面' : '切换 MV 画面'}
            aria-pressed={mvMode}
            className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{
              color: mvMode ? accentColor : fgSecondary,
              background: mvMode ? accentSoftColor : undefined,
            }}
          >
            <span className="inline-flex h-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current px-0.5 text-[9.5px] font-semibold leading-none">
              MV
            </span>
          </button>
        )}

        {hasDanmaku && onToggleDanmaku && (
          <button
            type="button"
            onClick={onToggleDanmaku}
            title={danmakuEnabled ? '关闭弹幕' : '开启弹幕（顶部半透明滚动）'}
            aria-label={danmakuEnabled ? '关闭弹幕' : '开启弹幕'}
            aria-pressed={danmakuEnabled}
            className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{
              color: danmakuEnabled ? accentColor : fgSecondary,
              background: danmakuEnabled ? accentSoftColor : undefined,
            }}
          >
            <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current text-[11px] font-medium leading-none">
              弹
            </span>
          </button>
        )}

        <button
          type="button"
          onClick={onToggleFloatingLyrics}
          title={
            isDesktopLyricsMode
              ? floatingLyricsOpen
                ? desktopLyricsLocked
                  ? '关闭桌面悬浮歌词（当前已锁定穿透）'
                  : '关闭桌面悬浮歌词'
                : '开启桌面悬浮歌词（独立透明穿透窗口）'
              : floatingLyricsOpen
                ? '关闭独立悬浮歌词'
                : '开启独立悬浮歌词（支持拖拽与画中画小窗）'
          }
          aria-label={
            isDesktopLyricsMode
              ? floatingLyricsOpen
                ? '关闭桌面悬浮歌词'
                : '开启桌面悬浮歌词'
              : floatingLyricsOpen
                ? '关闭悬浮歌词'
                : '开启悬浮歌词'
          }
          aria-pressed={floatingLyricsOpen}
          className="melo-pressable relative inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
          style={{
            color: floatingLyricsOpen ? accentColor : fgSecondary,
            background: floatingLyricsOpen ? accentSoftColor : undefined,
          }}
        >
          <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current text-[11px] font-medium leading-none">
            词
          </span>
          {isDesktopLyricsMode && floatingLyricsOpen && desktopLyricsLocked && (
            <span
              aria-hidden="true"
              className="absolute top-0.5 right-0.5 h-2 w-2 rounded-full bg-amber-400"
            />
          )}
        </button>

        {isDesktopLyricsMode &&
          floatingLyricsOpen &&
          desktopLyricsLocked &&
          onUnlockDesktopLyrics && (
            <button
              type="button"
              onClick={onUnlockDesktopLyrics}
              title="桌面歌词已锁定穿透 · 点击一键解锁"
              aria-label="一键解锁桌面歌词穿透"
              className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full text-amber-400 transition hover:bg-amber-400/15"
            >
              <Unlock className="h-3.5 w-3.5" />
            </button>
          )}

        <button
          type="button"
          onClick={onTogglePlaylistDrawer}
          title={`播放列表（当前 ${tracksCount} 首）`}
          aria-label="打开当前播放列表"
          aria-pressed={playlistDrawerOpen}
          className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
          style={{
            color: playlistDrawerOpen ? accentColor : fgSecondary,
            background: playlistDrawerOpen ? accentSoftColor : undefined,
          }}
        >
          <ListMusic className="h-[18px] w-[18px]" />
        </button>
      </div>
    </m.div>
  )
}
