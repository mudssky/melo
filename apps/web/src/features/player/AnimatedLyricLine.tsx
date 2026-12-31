import { type CSSProperties, memo, useEffect, useRef, useState } from 'react'
import {
  computeWordProgress,
  findActiveLyricIndex,
  type RichLyricLine,
  type TimedLyricLine,
} from '../../lib/lyrics'
import { getLivePlaybackSeconds } from './audioAnalyser'
import type { PlayerLyricsMotion } from './playerSkinStore'
import { usePlayerStore } from './playerStore'

/**
 * 60fps 实时播放秒数 Hook：
 * - 仅在可见且播放中时启动 `requestAnimationFrame`，实时从 `<audio>` 读取毫秒级播放时间，
 *   避免原生 `timeupdate`（约 4Hz）导致的逐字扫色卡顿；
 * - 暂停或页面关闭时立即取消帧循环，零空闲 CPU 占用。
 *
 * # 参数
 * - `active`：视图是否处于可见激活态
 * - `isPlaying`：当前是否处于播放态
 * - `fallbackSeconds`：Store 同步的回退秒数（暂停态、Seek 或 Daemon 模式下直接使用）
 *
 * # 返回值
 * - `number`：当前实时播放秒数
 */
export function useLivePlaybackTime(
  active: boolean,
  isPlaying: boolean,
  fallbackSeconds: number,
): number {
  const [liveTime, setLiveTime] = useState(fallbackSeconds)

  useEffect(() => {
    setLiveTime(fallbackSeconds)
  }, [fallbackSeconds])

  useEffect(() => {
    if (!active || !isPlaying || typeof window === 'undefined') return
    let rafId = 0
    const tick = () => {
      setLiveTime(getLivePlaybackSeconds(fallbackSeconds))
      rafId = window.requestAnimationFrame(tick)
    }
    rafId = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [active, isPlaying, fallbackSeconds])

  return liveTime
}

/**
 * 低频歌词行索引追踪 Hook（取代顶层 60fps `useLivePlaybackTime`）：
 * - 播放态每 100ms 从 `<audio>` 轻量采样当前秒数并二分定位激活行；
 * - **仅当 `activeIdx` 真正切换时才触发 React `setState`**，将顶层组件重渲染频率从 60Hz 降至 ~0.25Hz；
 * - 暂停、Seek 或 Daemon 模式下自动同步 `fallbackSeconds`，保证瞬时定位。
 *
 * # 参数
 * - `active`：视图是否可见激活
 * - `isPlaying`：当前是否处于播放态
 * - `timedLines`：已按时间轴排序的歌词行列表
 * - `fallbackSeconds`：Store 同步的回退秒数（用于暂停/Seek/Daemon 同步）
 *
 * # 返回值
 * - `number`：当前激活歌词行索引（无命中时为 `-1`）
 */
export function useActiveLyricIndex(
  active: boolean,
  isPlaying: boolean,
  timedLines: readonly TimedLyricLine[],
  fallbackSeconds: number,
  timeOffsetSeconds = 0,
): number {
  const fallbackRef = useRef(fallbackSeconds)
  fallbackRef.current = fallbackSeconds
  const offsetRef = useRef(timeOffsetSeconds)
  offsetRef.current = timeOffsetSeconds

  const [activeIdx, setActiveIdx] = useState(() =>
    findActiveLyricIndex(
      timedLines,
      Math.max(0, fallbackSeconds + timeOffsetSeconds),
    ),
  )

  useEffect(() => {
    const baseNow =
      active && isPlaying
        ? getLivePlaybackSeconds(fallbackSeconds)
        : fallbackSeconds
    const nextIdx = findActiveLyricIndex(
      timedLines,
      Math.max(0, baseNow + timeOffsetSeconds),
    )
    setActiveIdx((prev) => (prev === nextIdx ? prev : nextIdx))
  }, [active, isPlaying, timedLines, fallbackSeconds, timeOffsetSeconds])

  useEffect(() => {
    if (
      !active ||
      !isPlaying ||
      timedLines.length === 0 ||
      typeof window === 'undefined'
    ) {
      return
    }
    const timer = window.setInterval(() => {
      const now = Math.max(
        0,
        getLivePlaybackSeconds(fallbackRef.current) + offsetRef.current,
      )
      const nextIdx = findActiveLyricIndex(timedLines, now)
      setActiveIdx((prev) => (prev === nextIdx ? prev : nextIdx))
    }, 100)
    return () => {
      window.clearInterval(timer)
    }
  }, [active, isPlaying, timedLines])

  return activeIdx
}

interface WordSequenceProps {
  words: RichLyricLine['words']
  liveTimeSeconds: number
  motion: PlayerLyricsMotion
  accentColor: string
  unplayedColor: string
}

/** 渲染单行逐字渐变/弹跳切片（纯渲染视图，供静态时间与 60fps 局部驱动共用）。 */
function WordSequence({
  words,
  liveTimeSeconds,
  motion,
  accentColor,
  unplayedColor,
}: WordSequenceProps) {
  return (
    <>
      {words.map((word) => {
        const p = computeWordProgress(word, liveTimeSeconds)
        const arc = Math.sin(p * Math.PI)
        const isSweeping = p > 0 && p < 1
        const isPlayed = p >= 1
        const feather = 26
        const sweepPct = p * (100 + feather) - feather

        const wordStyle: CSSProperties = {
          display: 'inline-block',
          whiteSpace: 'pre-wrap',
          willChange: isSweeping ? 'transform, background-image' : undefined,
        }

        if (isPlayed) {
          wordStyle.color = accentColor
          if (motion === 'glow') {
            wordStyle.textShadow = `0 0 14px color-mix(in srgb, ${accentColor} 28%, transparent)`
          }
        } else if (isSweeping) {
          wordStyle.backgroundImage = `linear-gradient(90deg, ${accentColor} 0%, ${accentColor} ${Math.max(0, sweepPct).toFixed(1)}%, ${unplayedColor} ${Math.min(100, sweepPct + feather).toFixed(1)}%, ${unplayedColor} 100%)`
          wordStyle.WebkitBackgroundClip = 'text'
          wordStyle.backgroundClip = 'text'
          wordStyle.color = 'transparent'
          wordStyle.WebkitTextFillColor = 'transparent'
        } else {
          wordStyle.color = unplayedColor
        }

        if (motion === 'glow' && (isSweeping || isPlayed)) {
          const lift = isSweeping ? -1.4 * arc : -0.6
          wordStyle.transform = `translateY(${lift.toFixed(2)}px)`
        } else if (motion === 'bounce' && isSweeping) {
          const lift = -3.4 * arc
          const scale = 1 + 0.055 * arc
          wordStyle.transform = `translateY(${lift.toFixed(2)}px) scale(${scale.toFixed(3)})`
          wordStyle.textShadow = `0 0 10px color-mix(in srgb, ${accentColor} 38%, transparent)`
        }

        return (
          <span
            key={`${word.startTime}-${word.endTime}-${word.word}`}
            style={wordStyle}
          >
            {word.word}
          </span>
        )
      })}
    </>
  )
}

interface LiveWordSequenceProps {
  words: RichLyricLine['words']
  isPlaying: boolean
  liveRafActive: boolean
  timeOffsetSeconds?: number
  motion: PlayerLyricsMotion
  accentColor: string
  unplayedColor: string
}

/**
 * 局部 60fps 逐字扫色隔离层：
 * 仅在当前激活且包含逐字时间戳的单行挂载，使每帧 16ms 的 `setState` 局限在这一行内部，
 * 绝不向上波及 `ImmersivePlayer` / `ImmersiveLyricsStage` 或 `FloatingLyrics` 的其余 DOM 节点。
 */
function LiveWordSequence({
  words,
  isPlaying,
  liveRafActive,
  timeOffsetSeconds = 0,
  motion,
  accentColor,
  unplayedColor,
}: LiveWordSequenceProps) {
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
  const liveTimeSeconds = useLivePlaybackTime(
    liveRafActive,
    isPlaying,
    positionSeconds,
  )
  return (
    <WordSequence
      words={words}
      liveTimeSeconds={Math.max(0, liveTimeSeconds + timeOffsetSeconds)}
      motion={motion}
      accentColor={accentColor}
      unplayedColor={unplayedColor}
    />
  )
}

interface AnimatedLyricLineProps {
  /** 富歌词行（含逐字切片与可选双语翻译）。 */
  line: RichLyricLine
  /** 是否为当前正在演唱的激活行。 */
  active: boolean
  /** 可选外部传入的实时播放秒数（未启用局部 rAF 时使用）。 */
  liveTimeSeconds?: number
  /** 可选歌词时间偏移微调（秒，正值提前、负值延后）。 */
  timeOffsetSeconds?: number
  /** 是否在当前激活逐字行内部独立驱动 60fps rAF（避免顶层父组件每秒重渲染 60 次）。 */
  enableLiveRaf?: boolean
  /** 当前是否处于播放态（配合 `enableLiveRaf` 控制 rAF 启停）。 */
  isPlaying?: boolean
  /** 歌词动效模式。 */
  motion: PlayerLyricsMotion
  /** 高亮主题强调色（通常取自当前封面主色）。 */
  accentColor: string
  /** 激活行未唱到部分的过渡底色。 */
  unplayedColor: string
  /** 非激活行文字颜色。 */
  inactiveColor: string
  /** 副行翻译文字颜色。 */
  translationColor?: string
  /** 是否显示双语翻译副行（默认 `true`）。 */
  showTranslation?: boolean
  /** 文本对齐方式。 */
  align?: 'left' | 'center'
}

/**
 * 共享逐字动效歌词行组件（沉浸播放页与悬浮歌词条共用）：
 * - `glow`（轻盈渐变）：逐字柔边渐变羽化扫色 + 轻微浮光；
 * - `bounce`（逐字微弹）：逐字扫色 + 当前字轻快微弹上浮回落；
 * - `fade`（柔光渐显）：整行柔和跨色渐变过渡 + 辉光聚焦；
 * - `simple`（简约）：利落纯色高亮。
 *
 * # 参数
 * - `props`：`AnimatedLyricLineProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export const AnimatedLyricLine = memo(function AnimatedLyricLine({
  line,
  active,
  liveTimeSeconds,
  timeOffsetSeconds = 0,
  enableLiveRaf = false,
  isPlaying = false,
  motion,
  accentColor,
  unplayedColor,
  inactiveColor,
  translationColor,
  showTranslation = true,
  align = 'left',
}: AnimatedLyricLineProps) {
  const isWordAnimated =
    active &&
    (motion === 'glow' || motion === 'bounce') &&
    line.words.length > 0

  return (
    <span
      className={`flex min-w-0 flex-col ${
        align === 'center'
          ? 'items-center text-center'
          : 'items-start text-left'
      }`}
    >
      <span
        className="min-w-0 break-words leading-snug"
        style={{
          color: active
            ? isWordAnimated
              ? unplayedColor
              : accentColor
            : inactiveColor,
          transition:
            motion === 'fade'
              ? 'color 480ms cubic-bezier(0.22, 1, 0.36, 1), text-shadow 480ms ease'
              : 'color 260ms ease',
          textShadow:
            active && motion === 'fade'
              ? `0 0 22px color-mix(in srgb, ${accentColor} 34%, transparent)`
              : undefined,
        }}
      >
        {isWordAnimated ? (
          enableLiveRaf ? (
            <LiveWordSequence
              words={line.words}
              isPlaying={isPlaying}
              liveRafActive={enableLiveRaf}
              timeOffsetSeconds={timeOffsetSeconds}
              motion={motion}
              accentColor={accentColor}
              unplayedColor={unplayedColor}
            />
          ) : (
            <WordSequence
              words={line.words}
              liveTimeSeconds={Math.max(
                0,
                (liveTimeSeconds ?? 0) + timeOffsetSeconds,
              )}
              motion={motion}
              accentColor={accentColor}
              unplayedColor={unplayedColor}
            />
          )
        ) : (
          line.text
        )}
      </span>

      {showTranslation && line.translatedText && (
        <span
          className="mt-1 min-w-0 break-words text-[13px] font-normal leading-snug transition-opacity duration-300"
          style={{
            color: translationColor ?? inactiveColor,
            opacity: active ? 0.88 : 0.62,
          }}
        >
          {line.translatedText}
        </span>
      )}
    </span>
  )
})
