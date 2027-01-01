import {
  GripHorizontal,
  Lock,
  Minus,
  Pause,
  PictureInPicture2,
  Play,
  Plus,
  Rows2,
  SkipBack,
  SkipForward,
  Unlock,
  X,
} from 'lucide-react'
import type React from 'react'
import {
  findActiveLyricIndex,
  type RichLyricLine,
  type TimedLyricLine,
} from '../../lib/lyrics'
import { AnimatedLyricLine } from './AnimatedLyricLine'
import { buildLyricsFontStack } from './lyricsFontLoader'

/** 悬浮歌词字号档位。 */
export type FloatingLyricsFontSize = 'sm' | 'md' | 'lg'

/** 悬浮歌词宿主渲染模式：Web 页内悬浮条、浏览器 Document PiP 独立小窗、或未来 Tauri 桌面透明窗口。 */
export type FloatingLyricsHostMode = 'inline' | 'pip' | 'desktop'

export interface ResolvedFloatingLyrics {
  /** 当前主歌词行（高亮）。 */
  primary: string
  /** 下一句预览行（双行模式下显示）。 */
  secondary: string | null
  /** 可选双语翻译副行（独立桌面歌词与双语歌词场景展示）。 */
  translation?: string | null
  /** 是否命中真实时间轴同步歌词。 */
  synced: boolean
}

/**
 * 解析当前播放时刻应展示的主/副两行悬浮歌词（纯函数，Web / PiP / Tauri 桌面端共用）。
 *
 * # 参数
 * - `timedLines`：已排序时间轴歌词行
 * - `plainLyrics`：可选纯文本歌词回退
 * - `positionSeconds`：当前播放位置（秒）
 * - `fallbackTitle`：无歌词时的曲目标题占位
 * - `fallbackArtist`：无歌词时的艺人占位
 *
 * # 返回值
 * - `ResolvedFloatingLyrics`：当前高亮主行、下一句预览行与是否时间轴同步标记
 */
export function resolveFloatingLyricPair(
  timedLines: readonly TimedLyricLine[],
  plainLyrics: string | null | undefined,
  positionSeconds: number,
  fallbackTitle?: string | null,
  fallbackArtist?: string | null,
): ResolvedFloatingLyrics {
  if (timedLines.length > 0) {
    const activeIdx = findActiveLyricIndex(timedLines, positionSeconds)
    const idx = Math.max(0, activeIdx)
    const currentLine = timedLines[idx]?.text ?? ''
    const nextLine = timedLines[idx + 1]?.text ?? null
    return {
      primary: currentLine || fallbackTitle || '纯音乐，请欣赏',
      secondary: nextLine,
      synced: true,
    }
  }

  if (plainLyrics) {
    const lines = plainLyrics
      .split(/\r?\n/)
      .map((line) => line.replace(/^\[[^\]]+\]\s*/, '').trim())
      .filter(Boolean)
    if (lines.length > 0) {
      return {
        primary: lines[0] ?? '',
        secondary: lines[1] ?? null,
        synced: false,
      }
    }
  }

  if (fallbackTitle) {
    return {
      primary: fallbackTitle,
      secondary: fallbackArtist
        ? `${fallbackArtist} · 暂无内嵌歌词`
        : '暂无内嵌歌词',
      synced: false,
    }
  }

  return {
    primary: 'Melo 悬浮歌词',
    secondary: '播放任意曲目后自动同步滚动',
    synced: false,
  }
}

/**
 * 将悬浮歌词条的坐标钳制在当前可视窗口安全区域内，防止拖出屏幕或 resize 后丢失。
 *
 * # 参数
 * - `pos`：期望左上角坐标 `{ x, y }`
 * - `box`：悬浮条宽高 `{ width, height }`
 * - `viewport`：视口宽高 `{ width, height }`
 *
 * # 返回值
 * - `{ x: number; y: number }`：钳制后的安全坐标
 */
export function clampFloatingPosition(
  pos: { x: number; y: number },
  box: { width: number; height: number },
  viewport: { width: number; height: number },
): { x: number; y: number } {
  const margin = 12
  const maxX = Math.max(margin, viewport.width - box.width - margin)
  const maxY = Math.max(margin, viewport.height - box.height - margin)
  return {
    x: Math.round(Math.min(maxX, Math.max(margin, pos.x))),
    y: Math.round(Math.min(maxY, Math.max(margin, pos.y))),
  }
}

/**
 * 将悬浮歌词条的宽高钳制在舒适可读范围与当前视口内。
 *
 * # 参数
 * - `size`：期望宽高 `{ width, height }`
 * - `viewport`：当前视口宽高 `{ width, height }`
 *
 * # 返回值
 * - `{ width: number; height: number }`：钳制后的安全尺寸
 */
export function clampFloatingSize(
  size: { width: number; height: number },
  viewport: { width: number; height: number },
): { width: number; height: number } {
  const maxW = Math.max(320, Math.min(960, viewport.width - 24))
  const maxH = Math.max(92, Math.min(260, viewport.height - 80))
  return {
    width: Math.round(Math.min(maxW, Math.max(320, size.width))),
    height: Math.round(Math.min(maxH, Math.max(92, size.height))),
  }
}

const FONT_SIZE_ORDER: FloatingLyricsFontSize[] = ['sm', 'md', 'lg']

/**
 * 按步进调节字号档位（`sm` / `md` / `lg`）。
 */
export function stepFloatingFontSize(
  current: FloatingLyricsFontSize,
  delta: -1 | 1,
): FloatingLyricsFontSize {
  const idx = FONT_SIZE_ORDER.indexOf(current)
  const next = Math.max(0, Math.min(FONT_SIZE_ORDER.length - 1, idx + delta))
  return FONT_SIZE_ORDER[next] ?? 'md'
}

export interface FloatingLyricsSurfaceProps {
  /** 当前曲目标题。 */
  title?: string | null
  /** 当前艺人名。 */
  artist?: string | null
  /** 是否播放中。 */
  isPlaying: boolean
  /** 解析好的主/副歌词行。 */
  lyrics: ResolvedFloatingLyrics
  /** 可选当前富歌词行（传入时在悬浮条上同步开启 60fps 逐字柔滑扫色）。 */
  activeRichLine?: RichLyricLine | null
  /** 可选外部实时播放秒数；省略时由激活行内部按需独立驱动 60fps rAF。 */
  liveTimeSeconds?: number
  /** 字号档位。 */
  fontSize: FloatingLyricsFontSize
  /** 歌词专用字体族（`null`/`undefined` 表示跟随界面默认字体）。 */
  lyricsFontFamily?: string | null
  /** 歌词专用字重（`400` / `500` / `600`，缺省采用常规 500）。 */
  lyricsFontWeight?: number
  /** 是否双行展示（关闭则为极简单行）。 */
  twoLine: boolean
  /** 是否锁定位置（桌面端可映射为鼠标穿透）。 */
  locked: boolean
  /** 宿主环境模式（`inline` / `pip` / `desktop`）。 */
  hostMode?: FloatingLyricsHostMode
  /** 是否支持弹出浏览器原生 Document Picture-in-Picture 独立置顶窗。 */
  canPopoutPip?: boolean
  /** 拖拽句柄指针按下回调（仅 `inline` 模式下传入）。 */
  onDragHandlePointerDown?: (e: React.PointerEvent<HTMLDivElement>) => void
  onPrev: () => void
  onTogglePlay: () => void
  onNext: () => void
  onStepFontSize: (delta: -1 | 1) => void
  onToggleTwoLine: () => void
  onToggleLocked: () => void
  onTogglePip?: () => void
  onClose: () => void
}

/**
 * 与外层窗口彻底解耦的纯 React 悬浮歌词核心视图：
 * - 静默态只留清晰高对比度歌词（主行高亮、次行柔化），鼠标悬停才柔和浮现极简播控与调节条；
 * - 一份组件同时服务 Web 页内悬浮条、Chrome/Edge Document PiP 桌面置顶小窗，以及未来 Tauri v2 独立透明桌面歌词窗口。
 *
 * # 参数
 * - `props`：`FloatingLyricsSurfaceProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export function FloatingLyricsSurface({
  title,
  artist,
  isPlaying,
  lyrics,
  activeRichLine,
  liveTimeSeconds,
  fontSize,
  lyricsFontFamily = null,
  lyricsFontWeight = 500,
  twoLine,
  locked,
  hostMode = 'inline',
  canPopoutPip = false,
  onDragHandlePointerDown,
  onPrev,
  onTogglePlay,
  onNext,
  onStepFontSize,
  onToggleTwoLine,
  onToggleLocked,
  onTogglePip,
  onClose,
}: FloatingLyricsSurfaceProps) {
  const primarySizeClass =
    fontSize === 'sm'
      ? 'text-[16px] leading-snug'
      : fontSize === 'lg'
        ? 'text-[24px] leading-snug'
        : 'text-[20px] leading-snug'

  const secondarySizeClass =
    fontSize === 'sm'
      ? 'text-[12px]'
      : fontSize === 'lg'
        ? 'text-[15px]'
        : 'text-[13.5px]'

  const isPip = hostMode === 'pip'
  const isDesktop = hostMode === 'desktop'
  const desktopLocked = isDesktop && locked
  const lyricsFontStack = buildLyricsFontStack(lyricsFontFamily)
  const primaryWeight = Math.min(700, lyricsFontWeight + 100)
  const secondaryWeight = lyricsFontWeight === 600 ? 500 : 400
  const translationText = lyrics.translation?.trim() || null

  return (
    <div
      data-tauri-drag-region={isDesktop && !locked ? true : undefined}
      className={`group relative flex select-none flex-col justify-center overflow-hidden transition-colors duration-200 ${
        isPip
          ? 'h-full w-full px-4 py-3'
          : isDesktop
            ? desktopLocked
              ? 'h-full w-full rounded-2xl bg-transparent px-4 py-2'
              : `h-full w-full rounded-2xl border border-transparent px-5 py-2.5 hover:border-white/15 ${
                  isPlaying
                    ? 'bg-[#0f1115]/22 hover:bg-[#0f1115]/68'
                    : 'bg-[#0f1115]/48 hover:bg-[#0f1115]/74'
                }`
            : 'h-full w-full rounded-2xl border px-5 py-3 shadow-2xl'
      }`}
      style={{
        background: isDesktop
          ? undefined
          : isPip
            ? 'linear-gradient(135deg, #16181e 0%, #1e212a 100%)'
            : 'rgba(20, 22, 28, 0.92)',
        borderColor:
          isPip || isDesktop ? undefined : 'rgba(255, 255, 255, 0.14)',
        color: '#f5f6f8',
      }}
    >
      {/* 顶部悬浮极简工具条（桌面端锁定穿透时彻底隐藏交互控件；未锁定时悬停柔和显现） */}
      {!desktopLocked && (
        <div
          data-tauri-drag-region={isDesktop && !locked ? true : undefined}
          onPointerDown={
            hostMode === 'inline' && !locked
              ? onDragHandlePointerDown
              : undefined
          }
          className={`mb-1.5 flex items-center justify-between gap-2 text-[11px] transition-opacity duration-200 ${
            (hostMode === 'inline' || isDesktop) && !locked
              ? 'cursor-grab active:cursor-grabbing'
              : ''
          } ${
            isDesktop
              ? isPlaying
                ? 'opacity-0 group-hover:opacity-100'
                : 'opacity-75 group-hover:opacity-100'
              : isPlaying && locked
                ? 'opacity-0 group-hover:opacity-100'
                : 'opacity-55 group-hover:opacity-100'
          }`}
        >
          <div
            data-tauri-drag-region={isDesktop && !locked ? true : undefined}
            className="flex min-w-0 items-center gap-1.5 text-white/75"
          >
            {(hostMode === 'inline' || isDesktop) && !locked && (
              <GripHorizontal className="h-3.5 w-3.5 shrink-0 opacity-70" />
            )}
            <span className="truncate font-medium">
              {title
                ? `${title}${artist ? ` · ${artist}` : ''}`
                : isDesktop
                  ? 'Melo 桌面歌词'
                  : 'Melo 悬浮歌词'}
            </span>
          </div>

          {/* 播控与样式调节区（阻止拖拽指针事件冒泡） */}
          <div
            data-no-drag="true"
            className="flex shrink-0 items-center gap-0.5"
            onPointerDown={(e) => e.stopPropagation()}
          >
            <button
              type="button"
              onClick={onPrev}
              title="上一首"
              aria-label="悬浮歌词上一首"
              className="rounded p-1 text-white/75 hover:bg-white/12 hover:text-white"
            >
              <SkipBack className="h-3.5 w-3.5" />
            </button>
            <button
              type="button"
              onClick={onTogglePlay}
              title={isPlaying ? '暂停' : '播放'}
              aria-label={isPlaying ? '悬浮歌词暂停' : '悬浮歌词播放'}
              className="rounded p-1 text-white/90 hover:bg-white/12 hover:text-white"
            >
              {isPlaying ? (
                <Pause className="h-3.5 w-3.5" />
              ) : (
                <Play className="h-3.5 w-3.5" />
              )}
            </button>
            <button
              type="button"
              onClick={onNext}
              title="下一首"
              aria-label="悬浮歌词下一首"
              className="rounded p-1 text-white/75 hover:bg-white/12 hover:text-white"
            >
              <SkipForward className="h-3.5 w-3.5" />
            </button>

            <span className="mx-1 h-3 w-px bg-white/15" />

            <button
              type="button"
              disabled={fontSize === 'sm'}
              onClick={() => onStepFontSize(-1)}
              title="减小字号"
              aria-label="减小悬浮歌词字号"
              className="rounded p-1 text-white/75 hover:bg-white/12 hover:text-white disabled:opacity-30"
            >
              <Minus className="h-3 w-3" />
            </button>
            <button
              type="button"
              disabled={fontSize === 'lg'}
              onClick={() => onStepFontSize(1)}
              title="增大字号"
              aria-label="增大悬浮歌词字号"
              className="rounded p-1 text-white/75 hover:bg-white/12 hover:text-white disabled:opacity-30"
            >
              <Plus className="h-3 w-3" />
            </button>

            <button
              type="button"
              onClick={onToggleTwoLine}
              title={twoLine ? '切换为单行歌词' : '切换为双行歌词'}
              aria-label={twoLine ? '切换单行歌词' : '切换双行歌词'}
              className="rounded p-1 hover:bg-white/12"
              style={{
                color: twoLine ? '#f5b942' : 'rgba(255, 255, 255, 0.7)',
              }}
            >
              <Rows2 className="h-3.5 w-3.5" />
            </button>

            {hostMode !== 'pip' && (
              <button
                type="button"
                onClick={onToggleLocked}
                title={
                  isDesktop
                    ? locked
                      ? '解锁桌面歌词'
                      : '锁定桌面歌词（开启鼠标穿透）'
                    : locked
                      ? '解锁位置（允许拖动）'
                      : '锁定位置（防误拖）'
                }
                aria-label={locked ? '解锁悬浮歌词' : '锁定悬浮歌词'}
                className="rounded p-1 hover:bg-white/12"
                style={{
                  color: locked ? '#f5b942' : 'rgba(255, 255, 255, 0.7)',
                }}
              >
                {locked ? (
                  <Lock className="h-3.5 w-3.5" />
                ) : (
                  <Unlock className="h-3.5 w-3.5" />
                )}
              </button>
            )}

            {canPopoutPip && onTogglePip && (
              <button
                type="button"
                onClick={onTogglePip}
                title={
                  isPip
                    ? '收回至网页内悬浮条'
                    : '弹出系统级置顶独立小窗（切应用不消失）'
                }
                aria-label={isPip ? '退出独立悬浮小窗' : '打开独立悬浮小窗'}
                className="rounded p-1 hover:bg-white/12"
                style={{
                  color: isPip ? '#f5b942' : 'rgba(255, 255, 255, 0.75)',
                }}
              >
                <PictureInPicture2 className="h-3.5 w-3.5" />
              </button>
            )}

            <button
              type="button"
              onClick={onClose}
              title={isDesktop ? '关闭桌面歌词' : '关闭悬浮歌词'}
              aria-label="关闭悬浮歌词"
              className="rounded p-1 text-white/70 hover:bg-white/12 hover:text-white"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          </div>
        </div>
      )}

      {/* 主/译/副歌词文本区 */}
      <div
        data-tauri-drag-region={isDesktop && !locked ? true : undefined}
        data-lyrics-font-family={lyricsFontFamily ?? 'default'}
        className="flex flex-col items-center justify-center gap-0.5 py-0.5 text-center"
      >
        <div
          className={`w-full truncate tracking-wide transition-all duration-200 ${primarySizeClass}`}
          style={{
            fontFamily: lyricsFontStack,
            fontWeight: primaryWeight,
            color: lyrics.synced ? '#fff4d6' : '#f1f3f5',
            textShadow: desktopLocked
              ? '0 2px 12px rgba(0, 0, 0, 0.88), 0 0 3px rgba(0, 0, 0, 0.78)'
              : '0 2px 10px rgba(0, 0, 0, 0.62)',
          }}
        >
          {activeRichLine && lyrics.synced ? (
            <AnimatedLyricLine
              line={{ ...activeRichLine, translatedText: undefined }}
              active
              liveTimeSeconds={liveTimeSeconds}
              enableLiveRaf={liveTimeSeconds === undefined}
              isPlaying={isPlaying}
              motion="glow"
              accentColor="#ffd87a"
              unplayedColor="rgba(255, 255, 255, 0.6)"
              inactiveColor="rgba(255, 255, 255, 0.5)"
              align="center"
            />
          ) : (
            lyrics.primary
          )}
        </div>
        {translationText && (
          <div
            className={`w-full truncate transition-all duration-200 ${secondarySizeClass}`}
            style={{
              fontFamily: lyricsFontStack,
              fontWeight: secondaryWeight,
              color: 'rgba(255, 244, 214, 0.82)',
              textShadow: desktopLocked
                ? '0 1px 10px rgba(0, 0, 0, 0.85), 0 0 2px rgba(0, 0, 0, 0.72)'
                : '0 1px 6px rgba(0, 0, 0, 0.5)',
            }}
          >
            {translationText}
          </div>
        )}
        {twoLine && lyrics.secondary && (
          <div
            className={`w-full truncate transition-all duration-200 ${secondarySizeClass}`}
            style={{
              fontFamily: lyricsFontStack,
              fontWeight: secondaryWeight,
              color: 'rgba(255, 255, 255, 0.62)',
              textShadow: desktopLocked
                ? '0 1px 10px rgba(0, 0, 0, 0.85), 0 0 2px rgba(0, 0, 0, 0.72)'
                : '0 1px 6px rgba(0, 0, 0, 0.45)',
            }}
          >
            {lyrics.secondary}
          </div>
        )}
      </div>
    </div>
  )
}
