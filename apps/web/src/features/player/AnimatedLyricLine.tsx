import { type CSSProperties, useEffect, useState } from 'react'
import { computeWordProgress, type RichLyricLine } from '../../lib/lyrics'
import { getLivePlaybackSeconds } from './audioAnalyser'
import type { PlayerLyricsMotion } from './playerSkinStore'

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

interface AnimatedLyricLineProps {
  /** 富歌词行（含逐字切片与可选双语翻译）。 */
  line: RichLyricLine
  /** 是否为当前正在演唱的激活行。 */
  active: boolean
  /** 当前 60fps 实时播放秒数。 */
  liveTimeSeconds: number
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
export function AnimatedLyricLine({
  line,
  active,
  liveTimeSeconds,
  motion,
  accentColor,
  unplayedColor,
  inactiveColor,
  translationColor,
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
        {isWordAnimated
          ? line.words.map((word) => {
              const p = computeWordProgress(word, liveTimeSeconds)
              const arc = Math.sin(p * Math.PI)
              const isSweeping = p > 0 && p < 1
              const isPlayed = p >= 1
              const feather = 26
              const sweepPct = p * (100 + feather) - feather

              const wordStyle: CSSProperties = {
                display: 'inline-block',
                whiteSpace: 'pre-wrap',
                willChange: isSweeping
                  ? 'transform, background-image'
                  : undefined,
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
                wordStyle.filter = `drop-shadow(0 0 8px color-mix(in srgb, ${accentColor} 38%, transparent))`
              }

              return (
                <span
                  key={`${word.startTime}-${word.endTime}-${word.word}`}
                  style={wordStyle}
                >
                  {word.word}
                </span>
              )
            })
          : line.text}
      </span>

      {line.translatedText && (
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
}
