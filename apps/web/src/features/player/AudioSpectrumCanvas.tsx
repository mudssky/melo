import { useEffect, useRef } from 'react'
import { sampleNormalizedSpectrum } from './audioAnalyser'
import type { SpectrumStyle } from './playerSkinStore'

interface AudioSpectrumCanvasProps {
  styleType: SpectrumStyle
  isPlaying: boolean
  active: boolean
  colors: [string, string, string]
  className?: string
}

/**
 * 60fps 高清 Retina Canvas 实时音频频谱组件：
 * 支持 4 款质感频谱（律动双层柱 / 双轨丝带波 / 细密声纹条 / 山峦极光波），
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
  className = '',
}: AudioSpectrumCanvasProps) {
  const canvasRef = useRef<HTMLCanvasElement | null>(null)
  const binsRef = useRef<Float32Array>(new Float32Array(72))

  useEffect(() => {
    if (!active || styleType === 'none') return
    const canvas = canvasRef.current
    if (!canvas) return
    const ctx = canvas.getContext('2d')
    if (!ctx) return

    let rafId = 0
    let idleFrames = 0

    const syncCanvasSize = () => {
      const rect = canvas.getBoundingClientRect()
      const dpr = Math.min(window.devicePixelRatio || 1, 2)
      const targetW = Math.max(1, Math.round(rect.width * dpr))
      const targetH = Math.max(1, Math.round(rect.height * dpr))
      if (canvas.width !== targetW || canvas.height !== targetH) {
        canvas.width = targetW
        canvas.height = targetH
      }
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0)
      return { width: rect.width, height: rect.height }
    }

    const renderFrame = (timeMs: number) => {
      const { width, height } = syncCanvasSize()
      const bins = binsRef.current
      sampleNormalizedSpectrum(bins, isPlaying, timeMs)

      ctx.clearRect(0, 0, width, height)

      if (styleType === 'bars') {
        drawDualLayerBars(ctx, bins, width, height, colors)
      } else if (styleType === 'wave') {
        drawDualRibbonWaves(ctx, bins, width, height, colors, timeMs)
      } else if (styleType === 'fine-bars') {
        drawFineMirroredBars(ctx, bins, width, height, colors)
      } else if (styleType === 'hills') {
        drawAuroraHills(ctx, bins, width, height, colors, timeMs)
      }

      if (!isPlaying) {
        idleFrames += 1
        // 暂停后平滑落底约 40 帧即停止 rAF，做到真 0% 空闲 CPU
        if (idleFrames > 42) {
          ctx.clearRect(0, 0, width, height)
          return
        }
      } else {
        idleFrames = 0
      }

      rafId = window.requestAnimationFrame(renderFrame)
    }

    rafId = window.requestAnimationFrame(renderFrame)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [active, styleType, isPlaying, colors])

  if (styleType === 'none') return null

  return (
    <canvas
      ref={canvasRef}
      className={`pointer-events-none block h-full w-full ${className}`}
    />
  )
}

/** 样式 1：律动双层柱（居中聚焦、超细腻紧凑双层错峰圆角柱，两端自然渐隐）。 */
function drawDualLayerBars(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
): void {
  // 细柱宽 2.2px + 紧间距 2.6px，视觉密度贴近原生桌面音乐播放器
  const pitch = 4.8
  const barW = 2.2
  const barCount = Math.max(48, Math.min(144, Math.floor(width / pitch)))
  const totalW = barCount * pitch - (pitch - barW)
  const startX = (width - totalW) / 2

  // 居中聚焦包络：中心饱满，向左右两翼平滑衰减至 0
  const centerFocus = (ratio: number): number => {
    const dist = Math.abs(ratio - 0.5) * 2
    return Math.exp(-(dist * dist) * 3.8)
  }

  // 后层淡色错峰柔和波峰（同色系低透明，营造通透景深）
  ctx.save()
  ctx.fillStyle = colors[1]
  for (let i = 0; i < barCount; i += 1) {
    const ratio = (i + 0.5) / barCount
    const focus = centerFocus(ratio)
    const mirror = Math.abs(ratio - 0.5) * 2
    const idx = Math.min(
      bins.length - 1,
      Math.floor(mirror * (bins.length * 0.68)),
    )
    const shifted = bins[(idx + 6) % bins.length] ?? 0
    const h = Math.max(1.5, shifted * height * 0.96 * (0.06 + focus * 0.94))
    ctx.globalAlpha = focus * 0.3
    const x = startX + i * pitch
    ctx.beginPath()
    ctx.roundRect(x, height - h, barW, h, barW / 2)
    ctx.fill()
  }
  ctx.restore()

  // 前层主色律动柱（与高亮歌词/播放钮/进度圆点同色源）
  const grad = ctx.createLinearGradient(0, height, 0, height * 0.05)
  grad.addColorStop(0, colors[0])
  grad.addColorStop(1, colors[2])
  ctx.save()
  ctx.fillStyle = grad
  for (let i = 0; i < barCount; i += 1) {
    const ratio = (i + 0.5) / barCount
    const focus = centerFocus(ratio)
    const mirror = Math.abs(ratio - 0.5) * 2
    const idx = Math.min(
      bins.length - 1,
      Math.floor(mirror * (bins.length * 0.68)),
    )
    const v = bins[idx] ?? 0
    const h = Math.max(1.5, v * height * 0.88 * (0.05 + focus * 0.95))
    ctx.globalAlpha = 0.08 + focus * 0.78
    const x = startX + i * pitch
    ctx.beginPath()
    ctx.roundRect(x, height - h, barW, h, barW / 2)
    ctx.fill()
  }
  ctx.restore()
}

/** 样式 2：双轨丝带波（交叉柔滑正弦流光曲线）。 */
function drawDualRibbonWaves(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
  timeMs: number,
): void {
  let avgEnergy = 0
  for (let i = 0; i < 24; i += 1) avgEnergy += bins[i] ?? 0
  avgEnergy /= 24

  const layers = [
    {
      color: colors[0],
      alpha: 0.68,
      width: 2.4,
      freq: 2.2,
      speed: 0.0022,
      phase: 0,
      amp: 0.34,
    },
    {
      color: colors[1],
      alpha: 0.45,
      width: 1.9,
      freq: 3.1,
      speed: -0.0017,
      phase: 1.8,
      amp: 0.28,
    },
    {
      color: colors[2],
      alpha: 0.32,
      width: 1.4,
      freq: 1.7,
      speed: 0.0013,
      phase: 3.4,
      amp: 0.24,
    },
  ]

  const baseline = height * 0.56
  for (const layer of layers) {
    ctx.save()
    ctx.strokeStyle = layer.color
    ctx.globalAlpha = layer.alpha
    ctx.lineWidth = layer.width
    ctx.beginPath()
    const steps = 64
    for (let i = 0; i <= steps; i += 1) {
      const ratio = i / steps
      const x = ratio * width
      const envelope = Math.sin(ratio * Math.PI) ** 1.4
      const binVal =
        bins[Math.min(bins.length - 1, Math.floor(ratio * bins.length))] ?? 0
      const energy = avgEnergy * 0.55 + binVal * 0.45
      const y =
        baseline +
        Math.sin(
          ratio * Math.PI * 2 * layer.freq + timeMs * layer.speed + layer.phase,
        ) *
          height *
          layer.amp *
          envelope *
          (0.28 + energy * 1.1)
      if (i === 0) ctx.moveTo(x, y)
      else ctx.lineTo(x, y)
    }
    ctx.stroke()
    ctx.restore()
  }
}

/** 样式 3：细密声纹条（居中聚焦、极细高密度竖线渐变波峰）。 */
function drawFineMirroredBars(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
): void {
  const pitch = 3.6
  const lineW = 1.4
  const count = Math.max(64, Math.min(180, Math.floor(width / pitch)))
  const totalW = count * pitch - (pitch - lineW)
  const startX = (width - totalW) / 2
  const grad = ctx.createLinearGradient(0, height, 0, height * 0.08)
  grad.addColorStop(0, colors[0])
  grad.addColorStop(0.6, colors[1])
  grad.addColorStop(1, 'rgba(255, 255, 255, 0)')

  ctx.save()
  ctx.fillStyle = grad
  for (let i = 0; i < count; i += 1) {
    const ratio = i / Math.max(1, count - 1)
    const mirror = Math.abs(ratio - 0.5) * 2
    const focus = Math.exp(-(mirror * mirror) * 3.4)
    const idx = Math.min(
      bins.length - 1,
      Math.floor(mirror * (bins.length * 0.65)),
    )
    const v = bins[idx] ?? 0
    const h = Math.max(1.5, v * height * 0.9 * (0.05 + focus * 0.95))
    ctx.globalAlpha = 0.06 + focus * 0.72
    ctx.fillRect(startX + i * pitch, height - h, lineW, h)
  }
  ctx.restore()
}

/** 样式 4：山峦极光波（三层叠加半透明柔和极光山丘，默认样式）。 */
function drawAuroraHills(
  ctx: CanvasRenderingContext2D,
  bins: Float32Array,
  width: number,
  height: number,
  colors: [string, string, string],
  timeMs: number,
): void {
  const hills = [
    { color: colors[2], alpha: 0.24, offset: 0, scale: 0.92, shift: 0.0007 },
    { color: colors[1], alpha: 0.34, offset: 8, scale: 0.76, shift: -0.0009 },
    { color: colors[0], alpha: 0.44, offset: 16, scale: 0.58, shift: 0.0005 },
  ]

  for (const hill of hills) {
    const grad = ctx.createLinearGradient(0, height * 0.1, 0, height)
    grad.addColorStop(0, hill.color)
    grad.addColorStop(1, 'rgba(255, 255, 255, 0)')

    ctx.save()
    ctx.fillStyle = grad
    ctx.globalAlpha = hill.alpha
    ctx.beginPath()
    ctx.moveTo(0, height)

    const points = 12
    const coords: { x: number; y: number }[] = []
    for (let i = 0; i <= points; i += 1) {
      const ratio = i / points
      const x = ratio * width
      const envelope = Math.sin(ratio * Math.PI) ** 1.9
      const binIdx = (Math.floor(ratio * 28) + hill.offset) % bins.length
      const v = bins[binIdx] ?? 0
      const breath = 0.08 * Math.sin(timeMs * hill.shift + i * 1.1)
      const h = Math.max(
        1,
        (v * 0.85 + 0.1 + breath) * height * hill.scale * envelope,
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
