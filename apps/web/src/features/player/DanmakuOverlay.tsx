import { useMemo } from 'react'
import type { DanmakuItem } from '../downloads/downloadApi'

export interface DanmakuOverlayProps {
  items: DanmakuItem[]
  positionSeconds: number
  isPlaying: boolean
  enabled: boolean
  /** 显示区域占视口高度比例（默认 35% 顶部区域，不遮挡居中歌词；MV 模式可放宽至 65%）。 */
  regionPercent?: number
  /** 透明度（0.2..=1.0，默认 0.78）。 */
  opacity?: number
  /** 基础字号（px，默认 18）。 */
  fontSize?: number
  /** 单条滚动弹幕穿越屏幕总耗时（秒，默认 8.5s）。 */
  scrollDurationSeconds?: number
}

const MAX_VISIBLE_LANES = 8
const FIXED_DURATION_SECONDS = 4.2

interface PositionedDanmaku {
  key: string
  item: DanmakuItem
  lane: number
  progress: number
  isFixedTop: boolean
  isFixedBottom: boolean
}

/**
 * 二分查找第一个 `time >= target` 的索引，确保数千条弹幕下每帧计算依然 O(log N)。
 */
function lowerBound(items: DanmakuItem[], target: number): number {
  let lo = 0
  let hi = items.length
  while (lo < hi) {
    const mid = (lo + hi) >>> 1
    if (items[mid].time < target) {
      lo = mid + 1
    } else {
      hi = mid
    }
  }
  return lo
}

/**
 * 计算当前时刻活跃弹幕的泳道与位置进度（纯函数，便于单测）。
 */
export function computeActiveDanmaku(
  items: DanmakuItem[],
  positionSeconds: number,
  scrollDurationSeconds = 8.5,
  maxLanes = MAX_VISIBLE_LANES,
): PositionedDanmaku[] {
  if (items.length === 0 || !Number.isFinite(positionSeconds)) return []
  const windowStart = Math.max(0, positionSeconds - scrollDurationSeconds)
  const startIdx = lowerBound(items, windowStart)
  const endIdx = lowerBound(items, positionSeconds + 0.05)

  const active: PositionedDanmaku[] = []
  const laneLastStart = new Array<number>(maxLanes).fill(-999)

  for (let i = startIdx; i < endIdx && active.length < 48; i++) {
    const item = items[i]
    const age = positionSeconds - item.time
    if (age < 0) continue

    const isFixedTop = item.mode === 5
    const isFixedBottom = item.mode === 4
    const life =
      isFixedTop || isFixedBottom
        ? FIXED_DURATION_SECONDS
        : scrollDurationSeconds
    if (age > life) continue

    // 挑选最宽松的泳道，避免文字重叠
    let chosenLane = i % maxLanes
    for (let lane = 0; lane < maxLanes; lane++) {
      if (item.time - laneLastStart[lane] >= 1.6) {
        chosenLane = lane
        break
      }
    }
    laneLastStart[chosenLane] = item.time

    active.push({
      key: `${i}-${item.time}`,
      item,
      lane: chosenLane,
      progress: Math.min(1, Math.max(0, age / life)),
      isFixedTop,
      isFixedBottom,
    })
  }
  return active
}

/**
 * 沉浸播放页 B 站风格轻盈弹幕渲染层：
 * - 纯 GPU `translate3d` 合成，零布局重排；
 * - 默认限制在顶部 35% 区域半透明飘过，不遮挡居中歌词；
 * - 切到 MV 模式时自动放宽至 65% 画面区域。
 */
export function DanmakuOverlay({
  items,
  positionSeconds,
  isPlaying,
  enabled,
  regionPercent = 35,
  opacity = 0.78,
  fontSize = 18,
  scrollDurationSeconds = 8.5,
}: DanmakuOverlayProps) {
  const lanes = Math.max(
    3,
    Math.min(MAX_VISIBLE_LANES, Math.floor(regionPercent / 7)),
  )
  const active = useMemo(
    () =>
      enabled
        ? computeActiveDanmaku(
            items,
            positionSeconds,
            scrollDurationSeconds,
            lanes,
          )
        : [],
    [enabled, items, positionSeconds, scrollDurationSeconds, lanes],
  )

  if (!enabled || active.length === 0) return null

  const rowHeight = Math.round(fontSize * 1.55)

  return (
    <section
      aria-label="弹幕层"
      data-playing={isPlaying ? 'true' : 'false'}
      className="pointer-events-none absolute inset-x-0 top-14 z-[15] overflow-hidden select-none"
      style={{
        height: `${regionPercent}%`,
        opacity,
      }}
    >
      {active.map((entry) => {
        const topPx = entry.lane * rowHeight + 6
        const textStyle = {
          color: entry.item.color || '#FFFFFF',
          fontSize: `${fontSize}px`,
          lineHeight: `${rowHeight}px`,
          textShadow:
            '0 1px 3px rgba(0, 0, 0, 0.85), 0 0 1px rgba(0, 0, 0, 0.95)',
        }
        if (entry.isFixedTop || entry.isFixedBottom) {
          return (
            <div
              key={entry.key}
              className="absolute left-1/2 -translate-x-1/2 whitespace-nowrap font-semibold"
              style={{
                ...textStyle,
                top: entry.isFixedTop ? `${topPx}px` : undefined,
                bottom: entry.isFixedBottom ? `${topPx}px` : undefined,
              }}
            >
              {entry.item.text}
            </div>
          )
        }
        // 从右侧 100vw 平滑向左穿越到 -100% 自身宽度
        const xPercent = 100 - entry.progress * 145
        return (
          <div
            key={entry.key}
            className="absolute left-0 whitespace-nowrap font-semibold will-change-transform"
            style={{
              ...textStyle,
              top: `${topPx}px`,
              transform: `translate3d(${xPercent.toFixed(2)}vw, 0, 0)`,
            }}
          >
            {entry.item.text}
          </div>
        )
      })}
    </section>
  )
}
