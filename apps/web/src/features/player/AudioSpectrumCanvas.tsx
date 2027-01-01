import { useEffect, useRef } from 'react'
import { acquireSpectrumSource, isHeavyScrollActive } from './audioAnalyser'
import {
  DEFAULT_SPECTRUM_HEIGHT,
  DEFAULT_SPECTRUM_INTENSITY,
  DEFAULT_SPECTRUM_OPACITY,
  SPECTRUM_ADAPTIVE_CSS_HEIGHT,
  type SpectrumHeightSetting,
  type SpectrumStyle,
} from './playerSkinStore'
import { usePlayerStore } from './playerStore'

interface AudioSpectrumCanvasProps {
  styleType: SpectrumStyle
  isPlaying: boolean
  active: boolean
  colors: [string, string, string]
  /** 频谱可视槽高度（`'auto'` 走 `clamp(88px, 16dvh, 188px)` 自适应，或手动固定像素）。始终由外层定高容器测量，彻底杜绝 Canvas DPR 正反馈撑爆。 */
  height?: SpectrumHeightSetting
  /** 频谱跳动幅度倍率（默认 1.0，范围 0.3..=1.6）。 */
  intensity?: number
  /** 频谱整体视觉透明度（默认 0.70，范围 0.2..=1.0）。 */
  opacity?: number
  className?: string
}

/**
 * 平顶梯形窗函数（Tukey Window）：
 * 中间宽阔区间保持 `1.0` 充分展示多峰乐感，仅在左右边缘 `edgeRatio` 处丝滑余弦渐隐至 0，
 * 避免传统尖高斯窗把所有跳动挤死在正中央。
 */
function tukeyWindow(ratio: number, edgeRatio = 0.18): number {
  if (ratio <= 0 || ratio >= 1) return 0
  if (ratio < edgeRatio) {
    return 0.5 * (1 - Math.cos((Math.PI * ratio) / edgeRatio))
  }
  if (ratio > 1 - edgeRatio) {
    return 0.5 * (1 - Math.cos((Math.PI * (1 - ratio)) / edgeRatio))
  }
  return 1
}

/**
 * 频谱动态幅度塑形（防平顶削波）：
 * - `intensity <= 1`：温和线性缩放，保持原始频谱轮廓；
 * - `intensity > 1`：从持续高能量底噪中适度拉出波谷反差，再经 `tanh` 渐近软限幅，
 *   避免高潮段乘以高倍率后被 `Math.min(1, ...)` 硬切为平顶梯形。
 *
 * # 参数
 * - `raw`：原始归一化能量值（`0..=1`）
 * - `frameMean`：当前帧平均能量（用于判断副歌持续高底噪）
 * - `intensity`：用户设定的幅度倍率（`0.3..=1.6`）
 *
 * # 返回值
 * - `number`：塑形后的归一化能量值（`0..=1`）
 */
function shapeSpectrumBin(
  raw: number,
  frameMean: number,
  intensity: number,
): number {
  const clamped = Math.max(0, Math.min(1, raw))
  if (intensity <= 1) {
    return clamped * intensity
  }
  const boost = intensity - 1
  const carved = Math.max(0, clamped - frameMean * boost * 0.42)
  const driven = carved * (1 + boost * 1.15)
  const softLimited = Math.tanh(driven * 1.25) / Math.tanh(1.25 + boost * 0.55)
  return Math.max(0, Math.min(1, softLimited))
}

/**
 * 60fps 高清 Retina Canvas 实时音频频谱组件：
 * 支持 4 款宽幅多峰质感频谱（律动双层柱 / 双轨丝带波 / 细密声纹条 / 山峦极光波），
 * 仅在沉浸页打开、频谱开启且处于播放态时运行绘制循环，关闭零 CPU 占用。
 *
 * # 参数
 * - `styleType`：频谱样式
 * - `isPlaying`：是否播放中
 * - `active`：组件是否处于可见激活态
 * - `colors`：跟随当前封面主色的三段渐变色
 * - `className`：容器样式
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function AudioSpectrumCanvas({
  styleType,
  isPlaying,
  active,
  colors,
  height = DEFAULT_SPECTRUM_HEIGHT,
  intensity = DEFAULT_SPECTRUM_INTENSITY,
  opacity = DEFAULT_SPECTRUM_OPACITY,
  className = '',
}: AudioSpectrumCanvasProps) {
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const hostRef = useRef<HTMLDivElement | null>(null)
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const binsRef = useRef<Float32Array>(new Float32Array(96))
  const scaledBinsRef = useRef<Float32Array>(new Float32Array(96))
  const trailBinsRef = useRef<Float32Array>(new Float32Array(96))
  const intensityRef = useRef(intensity)
  intensityRef.current = intensity
  const colorsRef = useRef(colors)
  colorsRef.current = colors

  useEffect(() => {
    if (!active || styleType === 'none') return
    const host = hostRef.current
    const canvas = canvasRef.current
    if (!host || !canvas) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return

    const spectrumSource = acquireSpectrumSource(outputTarget)
    let rafId = 0
    let idleFrames = 0
    let cachedWidth = 0
    let cachedHeight = 0

    // 始终由 ResizeObserver + 初始化测量外层定高容器（host）并缓存尺寸，
    // 彻底消除 60fps renderFrame 内每帧调用 getBoundingClientRect() 导致的强制同步回流（Layout Thrashing）。
    const measureAndSyncCanvas = (nextWidth?: number, nextHeight?: number) => {
      let width = nextWidth
      let height = nextHeight
      if (width === undefined || height === undefined) {
        const rect = host.getBoundingClientRect()
        width = rect.width
        height = rect.height
      }
      cachedWidth = Math.max(0, width)
      cachedHeight = Math.max(0, height)
      const dpr = Math.min(window.devicePixelRatio || 1, 2)
      const targetW = Math.max(1, Math.round(cachedWidth * dpr))
      const targetH = Math.max(1, Math.round(cachedHeight * dpr))
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW
        canvas.height = targetH
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
    }

    measureAndSyncCanvas()

    let observer: ResizeObserver | null = null
    const handleWindowResize = () => {
      measureAndSyncCanvas()
    }
    if (typeof ResizeObserver !== 'undefined') {
      observer = new ResizeObserver((entries) => {
        const entry = entries[0]
        if (entry) {
          measureAndSyncCanvas(
            entry.contentRect.width,
            entry.contentRect.height,
          )
        } else {
          measureAndSyncCanvas()
        }
      })
      observer.observe(host)
    }
    window.addEventListener('resize', handleWindowResize)

    let lastScrollDrawMs = 0
    let gradCache: SpectrumGradientCache | null = null

    const getGradients = (
      height: number,
      colors: [string, string, string],
    ): SpectrumGradientCache => {
      const key = `${Math.round(height)}|${colors[0]}|${colors[1]}|${colors[2]}`
      if (gradCache && gradCache.key === key) {
        return gradCache
      }
      const barsFront = ctx.createLinearGradient(0, height, 0, height * 0.06)
      barsFront.addColorStop(0, colors[0])
      barsFront.addColorStop(1, colors[2])

      const fineBars = ctx.createLinearGradient(0, height, 0, height * 0.06)
      fineBars.addColorStop(0, colors[0])
      fineBars.addColorStop(0.58, colors[1])
      fineBars.addColorStop(1, 'rgba(255, 255, 255, 0)')

      const hillColors: [string, string, string] = [
        colors[2],
        colors[1],
        colors[0],
      ]
      const hills = hillColors.map((color) => {
        const g = ctx.createLinearGradient(0, height * 0.08, 0, height)
        g.addColorStop(0, color)
        g.addColorStop(1, 'rgba(255, 255, 255, 0)')
        return g
      }) as [CanvasGradient, CanvasGradient, CanvasGradient]

      gradCache = { key, barsFront, fineBars, hills }
      return gradCache
    }

    const renderFrame = (timeMs: number) => {
      const width = cachedWidth
      const height = cachedHeight
      if (width <= 0 || height <= 0) {
        rafId = window.requestAnimationFrame(renderFrame)
        return
      }
      // 播放列表等高密度虚拟列表正在高速滚动时自动降频至 ~12fps，优先礼让主线程与音频合成，停滚即无缝恢复 60fps
      if (isHeavyScrollActive(timeMs) && timeMs - lastScrollDrawMs < 85) {
        rafId = window.requestAnimationFrame(renderFrame)
        return
      }
      lastScrollDrawMs = timeMs
      const activeColors = colorsRef.current
      const rawBins = binsRef.current
      const bins = scaledBinsRef.current
      const trail = trailBinsRef.current
      spectrumSource.sample(rawBins, isPlaying, timeMs)

      const gain = Math.max(0.2, Math.min(1.6, intensityRef.current))
      let energySum = 0
      for (let i = 0; i < rawBins.length; i += 1) {
        energySum += rawBins[i] ?? 0
      }
      const frameMean = rawBins.length > 0 ? energySum / rawBins.length : 0
      for (let i = 0; i < rawBins.length; i += 1) {
        bins[i] = shapeSpectrumBin(rawBins[i] ?? 0, frameMean, gain)
      }

      // 维护后层慢落错峰缓冲：把中高频与低频交叉微偏后以更温柔的阻尼跟随，营造前后交错多层波浪
      for (let i = 0; i < bins.length; i += 1) {
        const shiftedIdx = (i + Math.floor(bins.length * 0.27)) % bins.length
        const mirroredIdx = bins.length - 1 - i
        const targetTrail =
          (bins[shiftedIdx] ?? 0) * 0.55 + (bins[mirroredIdx] ?? 0) * 0.45
        const prev = trail[i] ?? 0
        const alpha = targetTrail > prev ? 0.26 : 0.08
        trail[i] = prev + (targetTrail - prev) * alpha
      }

      ctx.clearRect(0, 0, width, height)
      const grads = getGradients(height, activeColors)

      if (styleType === 'bars') {
        drawDualLayerBars(ctx, bins, trail, width, height, activeColors, grads)
      } else if (styleType === 'wave') {
        drawDualRibbonWaves(ctx, bins, width, height, activeColors, timeMs)
      } else if (styleType === 'fine-bars') {
        drawFineBars(ctx, bins, width, height, grads.fineBars)
      } else if (styleType === 'hills') {
        drawAuroraHills(
          ctx,
          bins,
          trail,
          width,
          height,
          activeColors,
          grads.hills,
          timeMs,
        )
      }

      if (!isPlaying) {
        idleFrames += 1
        // 暂停后平滑落底约 42 帧即停止 rAF，做到真 0% 空闲 CPU
        if (idleFrames > 42) {
          ctx.clearRect(0, 0, width, height)
          rafId = 0
          return
        }
      } else {
        idleFrames = 0
      }

      rafId = window.requestAnimationFrame(renderFrame)
    }

    const scheduleFrame = () => {
      if (rafId === 0 && !document.hidden) {
        rafId = window.requestAnimationFrame(renderFrame)
      }
    }

    const stopFrame = () => {
      if (rafId !== 0) {
        window.cancelAnimationFrame(rafId)
        rafId = 0
      }
    }

    const handleVisibilityChange = () => {
      if (document.hidden) {
        stopFrame()
      } else {
        idleFrames = 0
        scheduleFrame()
      }
    }

    document.addEventListener('visibilitychange', handleVisibilityChange)
    scheduleFrame()
    return () => {
      stopFrame()
      spectrumSource.dispose()
      document.removeEventListener('visibilitychange', handleVisibilityChange)
      observer?.disconnect()
      window.removeEventListener('resize', handleWindowResize)
    }
  }, [active, styleType, isPlaying, outputTarget])

  if (styleType === 'none') return null

  const resolvedCssHeight =
    height === 'auto' ? SPECTRUM_ADAPTIVE_CSS_HEIGHT : `${height}px`

  return (
    <div
      ref={hostRef}
      data-testid="spectrum-canvas-host"
      data-height-mode={height === 'auto' ? 'auto' : 'fixed'}
      className={`pointer-events-none relative w-full overflow-hidden transition-[height,opacity] duration-200 ${className}`}
      style={{
        height: resolvedCssHeight,
        opacity,
      }}
    >
      <canvas
        ref={canvasRef}
        className="pointer-events-none block"
        style={{ width: '100%', height: '100%' }}
      />
    </div>
  )
}

/** 从归一化频谱数组中按浮点索引线性插值，保证任意宽度下柱群波峰丝滑无锯齿。 */
function sampleSmoothBin(bins: Float32Array, ratio: number): number {
  const maxIdx = bins.length - 1
  if (maxIdx <= 0) return bins[0] ?? 0
  const pos = Math.max(0, Math.min(maxIdx, ratio * maxIdx))
  const lo = Math.floor(pos)
  const hi = Math.min(maxIdx, lo + 1)
  const frac = pos - lo
  return (bins[lo] ?? 0) * (1 - frac) + (bins[hi] ?? 0) * frac
}

interface SpectrumGradientCache {
  key: string
  barsFront: CanvasGradient
  fineBars: CanvasGradient
  hills: [CanvasGradient, CanvasGradient, CanvasGradient]
}

/** 透明度分桶合并阈值：将数百根细柱/声纹条归入 4 档透明度一次 fill，减少 95%+ Canvas 绘制指令。 */
const BAR_ALPHA_BUCKETS = [0.18, 0.42, 0.66, 0.88] as const
const TRAIL_ALPHA_BUCKETS = [0.12, 0.22, 0.34] as const

function pickBucketIndex(alpha: number, buckets: readonly number[]): number {
  let bestIdx = 0
  let bestDiff = Number.POSITIVE_INFINITY
  for (let i = 0; i < buckets.length; i += 1) {
    const diff = Math.abs(alpha - (buckets[i] ?? 0))
    if (diff < bestDiff) {
      bestDiff = diff
      bestIdx = i
    }
  }
  return bestIdx
}

/** 样式 1：律动双层柱（宽幅非对称多峰 + 前后错峰慢落圆角细柱 + 两翼柔和渐隐，按透明度分桶合并绘制）。 */
function drawDualLayerBars(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  trail: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
  grads: SpectrumGradientCache,
): void {
  const pitch = 5.2
  const barW = 2.4
  const radius = barW / 2
  const barCount = Math.max(56, Math.min(156, Math.floor(width / pitch)))
  const totalW = barCount * pitch - (pitch - barW)
  const startX = (width - totalW) / 2

  // 后层淡色错峰慢落波峰（合并为 3 档透明度批量 fill）
  const trailGroups: Array<Array<[number, number]>> = TRAIL_ALPHA_BUCKETS.map(
    () => [],
  )
  for (let i = 0; i < barCount; i += 1) {
    const ratio = (i + 0.5) / barCount
    const win = tukeyWindow(ratio, 0.16)
    const v = sampleSmoothBin(trail, ratio)
    const h = Math.max(1.5, (v * 0.94 + 0.03) * height * (0.04 + win * 0.96))
    const alpha = win * (0.14 + v * 0.24)
    trailGroups[pickBucketIndex(alpha, TRAIL_ALPHA_BUCKETS)]?.push([
      startX + i * pitch,
      h,
    ])
  }
  ctx.save()
  ctx.fillStyle = colors[1]
  for (let b = 0; b < TRAIL_ALPHA_BUCKETS.length; b += 1) {
    const list = trailGroups[b]
    if (!list || list.length === 0) continue
    ctx.globalAlpha = TRAIL_ALPHA_BUCKETS[b] ?? 0.2
    ctx.beginPath()
    for (let k = 0; k < list.length; k += 1) {
      const [x, h] = list[k] as [number, number]
      ctx.roundRect(x, height - h, barW, h, radius)
    }
    ctx.fill()
  }
  ctx.restore()

  // 前层主色实时多峰律动柱（合并为 4 档透明度批量 fill + 复用渐变）
  const frontGroups: Array<Array<[number, number]>> = BAR_ALPHA_BUCKETS.map(
    () => [],
  )
  for (let i = 0; i < barCount; i += 1) {
    const ratio = (i + 0.5) / barCount
    const win = tukeyWindow(ratio, 0.16)
    const v = sampleSmoothBin(bins, ratio)
    const h = Math.max(1.5, (v * 0.92 + 0.02) * height * (0.04 + win * 0.96))
    const alpha = 0.06 + win * (0.28 + v * 0.62)
    frontGroups[pickBucketIndex(alpha, BAR_ALPHA_BUCKETS)]?.push([
      startX + i * pitch,
      h,
    ])
  }
  ctx.save()
  ctx.fillStyle = grads.barsFront
  for (let b = 0; b < BAR_ALPHA_BUCKETS.length; b += 1) {
    const list = frontGroups[b]
    if (!list || list.length === 0) continue
    ctx.globalAlpha = BAR_ALPHA_BUCKETS[b] ?? 0.5
    ctx.beginPath()
    for (let k = 0; k < list.length; k += 1) {
      const [x, h] = list[k] as [number, number]
      ctx.roundRect(x, height - h, barW, h, radius)
    }
    ctx.fill()
  }
  ctx.restore()
}

/** 样式 2：双轨丝带波（多频段驱动的交叉柔滑流光丝带曲线）。 */
function drawDualRibbonWaves(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
  timeMs: number,
): void {
  const layers = [
    {
      color: colors[0],
      alpha: 0.72,
      width: 2.3,
      freq: 2.8,
      speed: 0.0021,
      phase: 0,
      amp: 0.36,
      bandShift: 0,
    },
    {
      color: colors[1],
      alpha: 0.48,
      width: 1.8,
      freq: 3.9,
      speed: -0.0017,
      phase: 1.9,
      amp: 0.3,
      bandShift: 0.25,
    },
    {
      color: colors[2],
      alpha: 0.34,
      width: 1.35,
      freq: 2.1,
      speed: 0.0013,
      phase: 3.5,
      amp: 0.24,
      bandShift: 0.5,
    },
  ]

  const baseline = height * 0.54
  for (const layer of layers) {
    ctx.save()
    ctx.strokeStyle = layer.color
    ctx.globalAlpha = layer.alpha
    ctx.lineWidth = layer.width
    ctx.beginPath()
    const steps = 84
    for (let i = 0; i <= steps; i += 1) {
      const ratio = i / steps
      const x = ratio * width
      const win = tukeyWindow(ratio, 0.16)
      const binRatio = (ratio + layer.bandShift) % 1
      const localEnergy = sampleSmoothBin(bins, binRatio)
      const y =
        baseline +
        Math.sin(
          ratio * Math.PI * 2 * layer.freq + timeMs * layer.speed + layer.phase,
        ) *
          height *
          layer.amp *
          win *
          (0.2 + localEnergy * 1.15)
      if (i === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.stroke()
    ctx.restore()
  }
}

/** 样式 3：细密声纹条（宽幅非对称高密度极细竖线多峰波群，按 4 档透明度分桶合并批量绘制，200 次调用压至 4 次）。 */
function drawFineBars(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  grad: CanvasGradient,
): void {
  const pitch = 3.6
  const lineW = 1.5
  const count = Math.max(72, Math.min(200, Math.floor(width / pitch)))
  const totalW = count * pitch - (pitch - lineW)
  const startX = (width - totalW) / 2

  const groups: Array<Array<[number, number]>> = BAR_ALPHA_BUCKETS.map(() => [])
  for (let i = 0; i < count; i += 1) {
    const ratio = i / Math.max(1, count - 1)
    const win = tukeyWindow(ratio, 0.15)
    const v = sampleSmoothBin(bins, ratio)
    const h = Math.max(1.5, v * height * 0.94 * (0.04 + win * 0.96))
    const alpha = 0.05 + win * (0.24 + v * 0.62)
    groups[pickBucketIndex(alpha, BAR_ALPHA_BUCKETS)]?.push([
      startX + i * pitch,
      h,
    ])
  }

  ctx.save()
  ctx.fillStyle = grad
  for (let b = 0; b < BAR_ALPHA_BUCKETS.length; b += 1) {
    const list = groups[b]
    if (!list || list.length === 0) continue
    ctx.globalAlpha = BAR_ALPHA_BUCKETS[b] ?? 0.5
    ctx.beginPath()
    for (let k = 0; k < list.length; k += 1) {
      const [x, h] = list[k] as [number, number]
      ctx.rect(x, height - h, lineW, h)
    }
    ctx.fill()
  }
  ctx.restore()
}

/** 样式 4：山峦极光波（三层叠加非对称多峰柔和极光山丘，默认样式，复用缓存渐变）。 */
function drawAuroraHills(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  trail: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
  hillGrads: [CanvasGradient, CanvasGradient, CanvasGradient],
  timeMs: number,
): void {
  const hills = [
    {
      source: trail,
      color: colors[2],
      grad: hillGrads[0],
      alpha: 0.26,
      scale: 0.94,
      shift: 0.0007,
      phase: 0.4,
    },
    {
      source: bins,
      color: colors[1],
      grad: hillGrads[1],
      alpha: 0.36,
      scale: 0.82,
      shift: -0.0009,
      phase: 2.1,
    },
    {
      source: bins,
      color: colors[0],
      grad: hillGrads[2],
      alpha: 0.48,
      scale: 0.68,
      shift: 0.0006,
      phase: 4.0,
    },
  ]

  for (const hill of hills) {
    ctx.save()
    ctx.fillStyle = hill.grad
    ctx.globalAlpha = hill.alpha
    ctx.beginPath()
    ctx.moveTo(0, height)

    const points = 18
    const coords: { x: number; y: number }[] = []
    for (let i = 0; i <= points; i += 1) {
      const ratio = i / points
      const x = ratio * width
      const win = tukeyWindow(ratio, 0.18)
      const sampleRatio =
        hill.color === colors[0] ? (ratio * 0.85 + 0.08) % 1 : ratio
      const v = sampleSmoothBin(hill.source, sampleRatio)
      const breath =
        0.05 * Math.sin(timeMs * hill.shift + i * 1.15 + hill.phase)
      const h = Math.max(
        1,
        (v * 0.88 + 0.08 + breath) * height * hill.scale * win,
      )
      coords.push({ x, y: height - h })
    }

    for (let i = 0; i < coords.length; i += 1) {
      const curr = coords[i]
      if (!curr) continue
      const next = coords[i + 1]
      if (i === 0) {
        ctx.lineTo(curr.x, curr.y)
      }
      if (next) {
        const midX = (curr.x + next.x) / 2
        const midY = (curr.y + next.y) / 2
        ctx.quadraticCurveTo(curr.x, curr.y, midX, midY)
      } else {
        ctx.lineTo(curr.x, curr.y)
      }
    }
    ctx.lineTo(width, height)
    ctx.closePath()
    ctx.fill()
    ctx.restore()
  }
}
