/**
 * Web Audio API 实时频谱采样桥（供沉浸播放页 Canvas 音频频谱使用）：
 * - 仅在频谱实际激活时才惰性创建 `AudioContext` 与 `AnalyserNode`（`fftSize = 512` 高频段分辨率）；
 * - 采用对数音乐频带映射 + 心理声学高频补偿 + 自适应 AGC 归一化 + 空间柔和滤波 + 快升慢降阻尼，
 *   让低音鼓点、人声中频与高频泛音在水平宽域上自然涌现多个独立起伏的音乐波峰；
 * - 若受限环境无法接入 Web Audio，提供平滑的多峰降级律动波形，绝不阻塞或静音原音频播放。
 */

interface AnalyserBinding {
  audioEl: HTMLAudioElement
  context: AudioContext
  analyser: AnalyserNode
  sourceNode: AudioNode
  buffer: Uint8Array<ArrayBuffer>
}

let currentAudioElement: HTMLAudioElement | null = null
let currentStreamOffsetGetter: (() => number) | null = null
let binding: AnalyserBinding | null = null
let runningAgcPeak = 0.55
let scrollYieldUntilMs = 0

/**
 * 标记高密度虚拟列表正在滚动，通知背景频谱在短时间窗口内自动降频礼让主线程（零 React 重渲染），
 * 防止 macOS 浏览器滚动合成与 60fps Canvas 同时抢占主线程导致 CoreAudio 出现微弱噪点。
 *
 * # 参数
 * - `holdMs`：滚动结束后的平滑恢复缓冲时长（默认 `180ms`）
 *
 * # 返回值
 * - `void`
 */
export function notifyHeavyScrollActivity(holdMs = 180): void {
  const now =
    typeof performance !== 'undefined' ? performance.now() : Date.now()
  scrollYieldUntilMs = Math.max(scrollYieldUntilMs, now + holdMs)
}

/**
 * 判断当前是否处于虚拟列表滚动礼让窗口内。
 *
 * # 参数
 * - `nowMs`：当前单调时间戳（毫秒）
 *
 * # 返回值
 * - `boolean`：`true` 表示应临时节流背景频谱重绘
 */
export function isHeavyScrollActive(
  nowMs = typeof performance !== 'undefined' ? performance.now() : Date.now(),
): boolean {
  return nowMs < scrollYieldUntilMs
}

/**
 * 注册当前全局 `<audio>` 宿主元素及服务端偏移读取器（由 `AudioPlaybackBridge` 调用）。
 *
 * # 参数
 * - `el`：隐藏的 `<audio>` 元素
 * - `offsetGetter`：可选服务端起播偏移读取器（秒）
 *
 * # 返回值
 * - `void`
 */
export function registerAudioElementForSpectrum(
  el: HTMLAudioElement | null,
  offsetGetter?: (() => number) | null,
): void {
  currentAudioElement = el
  currentStreamOffsetGetter = offsetGetter ?? null
}

/**
 * 读取当前 60fps 毫秒级精确播放秒数（供逐字卡拉 OK 歌词动画使用，避免 `<audio>` `timeupdate` 每 250ms 一跳的卡顿）。
 *
 * # 参数
 * - `fallbackSeconds`：未加载本地 `<audio>` 或 Daemon 模式时的回退秒数
 *
 * # 返回值
 * - `number`：当前实时播放秒数
 */
export function getLivePlaybackSeconds(fallbackSeconds: number): number {
  const el = currentAudioElement
  if (
    el &&
    !el.paused &&
    el.readyState >= 1 &&
    Number.isFinite(el.currentTime)
  ) {
    const offset = currentStreamOffsetGetter?.() ?? 0
    return Math.max(0, offset + el.currentTime)
  }
  return Math.max(0, fallbackSeconds)
}

/**
 * 将原始 FFT 字节频域数组按人耳对数频带映射为宽幅多峰频谱能量（纯函数，可用于离线单测）。
 *
 * 相比线性切分，对数映射把低音鼓点、人声基频与高频泛音自然铺展到左/中/右各段，
 * 配合高频心理声学补偿与三点空间高斯平滑，避免所有能量挤在单一中心峰。
 *
 * # 参数
 * - `fftBytes`：Web Audio `getByteFrequencyData` 输出字节数组（`0..=255`）
 * - `bandCount`：目标输出频带数量
 * - `agcReference`：当前自适应归一化参考峰值（`0.25..=1.0`）
 *
 * # 返回值
 * - `{ bands: Float32Array; framePeak: number }`：空间平滑后的各频带归一化能量与本帧原始峰值
 */
export function mapLogFrequencyBands(
  fftBytes: ArrayLike<number>,
  bandCount: number,
  agcReference = 0.72,
): { bands: Float32Array; framePeak: number } {
  const out = new Float32Array(bandCount)
  if (bandCount <= 0 || fftBytes.length < 4) {
    return { bands: out, framePeak: 0 }
  }

  const minBin = 1
  const maxBin = Math.max(
    minBin + 2,
    Math.min(fftBytes.length - 1, Math.floor(fftBytes.length * 0.76)),
  )
  const raw = new Float32Array(bandCount)
  let framePeak = 0

  for (let i = 0; i < bandCount; i += 1) {
    const r0 = i / bandCount
    const r1 = (i + 1) / bandCount
    const f0 = minBin + (maxBin - minBin) * r0 ** 1.65
    const f1 = minBin + (maxBin - minBin) * r1 ** 1.65
    const start = Math.floor(f0)
    const end = Math.max(start + 1, Math.ceil(f1))

    let weightedSum = 0
    let peak = 0
    let count = 0
    for (let b = start; b < end && b < fftBytes.length; b += 1) {
      const v = (fftBytes[b] ?? 0) / 255
      weightedSum += v
      if (v > peak) peak = v
      count += 1
    }
    const avg = count > 0 ? weightedSum / count : 0
    // 兼顾瞬态鼓点峰值与稳态人声平均能量
    const blended = peak * 0.65 + avg * 0.35
    // 高频听感倾斜补偿：避免中高频能量天然衰减导致右侧一直发平
    const midRatio = (i + 0.5) / bandCount
    const tilt = 0.78 + 0.58 * midRatio ** 0.72
    const val = blended * tilt
    raw[i] = val
    if (val > framePeak) framePeak = val
  }

  const normDenom = Math.max(0.28, agcReference)
  for (let i = 0; i < bandCount; i += 1) {
    const prev = raw[Math.max(0, i - 1)] ?? 0
    const curr = raw[i] ?? 0
    const next = raw[Math.min(bandCount - 1, i + 1)] ?? 0
    // 三点柔和空间滤波，塑造流畅起伏的多重波峰轮廓
    const smoothed = prev * 0.22 + curr * 0.56 + next * 0.22
    const scaled = Math.min(1, smoothed / normDenom)
    // 轻度伽马塑形：压低底噪，突出清晰波峰层次
    out[i] = scaled ** 1.28
  }

  return { bands: out, framePeak }
}

/**
 * 创建优先保障播放平稳度的 `AudioContext`（显式指定 `latencyHint: 'playback'`，
 * 避免 macOS CoreAudio 下默认低延迟 `'interactive'` 缓冲在渲染抖动时出现欠载爆音）。
 *
 * # 参数
 * - `AudioCtx`：当前运行环境的 `AudioContext` 构造函数
 *
 * # 返回值
 * - `AudioContext`：新建的音频上下文实例
 */
export function createPlaybackAudioContext(
  AudioCtx: typeof AudioContext,
): AudioContext {
  try {
    return new AudioCtx({ latencyHint: 'playback' })
  } catch {
    return new AudioCtx()
  }
}

/**
 * 判断当前浏览器是否运行在 macOS 桌面环境。
 * macOS CoreAudio 下，无论是 `createMediaElementSource` 还是 `captureStream`，
 * 只要前端从 `<audio>` 切入 Web Audio 管线都会在起播与高速滚动时引入微弱噼啪噪点；
 * 因此 macOS 浏览器默认保持 `<audio>` 100% 原生硬件直出，频谱走平滑多峰律动以保证音质零劣化。
 */
export function isMacOsBrowser(): boolean {
  if (typeof navigator === 'undefined') return false
  const platform = navigator.platform || ''
  const ua = navigator.userAgent || ''
  return /mac/i.test(platform) || /macintosh|mac os x/i.test(ua)
}

/** 仅用于单测重置模块级频谱绑定状态。 */
export function resetAudioAnalyserForTest(): void {
  if (binding) {
    try {
      binding.sourceNode.disconnect()
      binding.analyser.disconnect()
      void binding.context.close()
    } catch {
      // 测试清理忽略关闭异常
    }
  }
  binding = null
  currentAudioElement = null
  currentStreamOffsetGetter = null
  runningAgcPeak = 0.55
  scrollYieldUntilMs = 0
}

/**
 * 惰性建立并恢复 Web Audio `AnalyserNode` 链路：
 * - **macOS 浏览器**：拒绝劫持 `<audio>`，直接返回 `null` 保持 100% 原生 CoreAudio 纯净直出（杜绝起播与滚动噪点），
 *   频谱平滑降级为内置多峰律动波形；
 * - **Windows / Linux 浏览器**：采用 `{ latencyHint: 'playback' }` + `GainNode` 25ms 软淡入接入真实 FFT 频谱。
 */
export function ensureAnalyserBinding(): AnalyserBinding | null {
  if (!currentAudioElement || typeof window === 'undefined') return null
  if (isMacOsBrowser()) return null

  const el = currentAudioElement
  if (binding && binding.audioEl === el) {
    if (binding.context.state === 'suspended') {
      void binding.context.resume().catch(() => {})
    }
    return binding
  }

  const AudioCtx = window.AudioContext || window.webkitAudioContext
  if (!AudioCtx) return null

  try {
    const context = createPlaybackAudioContext(AudioCtx)
    const sourceNode = context.createMediaElementSource(el)
    const analyser = context.createAnalyser()
    analyser.fftSize = 512
    analyser.smoothingTimeConstant = 0.78
    sourceNode.connect(analyser)

    if (typeof context.createGain === 'function') {
      const gain = context.createGain()
      const t0 = context.currentTime
      gain.gain.setValueAtTime(0.001, t0)
      gain.gain.linearRampToValueAtTime(1, t0 + 0.025)
      analyser.connect(gain)
      gain.connect(context.destination)
    } else {
      analyser.connect(context.destination)
    }

    const buffer = new Uint8Array(new ArrayBuffer(analyser.frequencyBinCount))
    binding = {
      audioEl: el,
      context,
      analyser,
      sourceNode,
      buffer,
    }
    if (context.state === 'suspended') {
      void context.resume().catch(() => {})
    }
    return binding
  } catch {
    return null
  }
}

/**
 * 采样当前音频频谱并归一化到 `0..=1` 区间填充进 `target`（支持任意柱数）。
 *
 * # 参数
 * - `target`：输出数组（长度即频谱采样点数）
 * - `isPlaying`：当前是否处于播放中
 * - `timeMs`：当前帧时间戳（用于 Daemon 模式或极少数受限环境平滑柔和多峰律动）
 *
 * # 返回值
 * - 无
 */
export function sampleNormalizedSpectrum(
  target: Float32Array,
  isPlaying: boolean,
  timeMs: number,
): void {
  const count = target.length
  if (count === 0) return

  if (!isPlaying) {
    for (let i = 0; i < count; i += 1) {
      target[i] = (target[i] ?? 0) * 0.85
    }
    return
  }

  const active = ensureAnalyserBinding()
  if (active) {
    active.analyser.getByteFrequencyData(active.buffer)
    let energySum = 0
    for (let i = 1; i < active.buffer.length; i += 1) {
      energySum += active.buffer[i] ?? 0
    }
    if (energySum > 0) {
      const { bands, framePeak } = mapLogFrequencyBands(
        active.buffer,
        count,
        runningAgcPeak,
      )
      // 平滑 AGC：强节奏快速抬升防爆顶，轻柔乐段缓缓降回保持律动幅度
      if (framePeak > runningAgcPeak) {
        runningAgcPeak = runningAgcPeak * 0.76 + framePeak * 0.24
      } else {
        runningAgcPeak = Math.max(0.32, runningAgcPeak * 0.992)
      }

      for (let i = 0; i < count; i += 1) {
        const nextVal = bands[i] ?? 0
        const prevVal = target[i] ?? 0
        // 快升慢降阻尼：鼓点起峰利落，回落丝滑有呼吸感
        const alpha = nextVal > prevVal ? 0.56 : 0.17
        target[i] = prevVal + (nextVal - prevVal) * alpha
      }
      return
    }
  }

  // Daemon 远端出声或刚起播首帧尚未产出频谱时的多峰流动律动占位（3~4 个错落波峰）
  const t = timeMs * 0.0022
  const peakCenters = [
    { pos: 0.2 + 0.05 * Math.sin(t * 0.7), width: 0.11, amp: 0.74, phase: 0 },
    { pos: 0.44 + 0.06 * Math.cos(t * 0.9), width: 0.1, amp: 0.58, phase: 1.7 },
    {
      pos: 0.67 + 0.05 * Math.sin(t * 1.1),
      width: 0.12,
      amp: 0.68,
      phase: 3.1,
    },
    {
      pos: 0.83 + 0.03 * Math.cos(t * 0.8),
      width: 0.08,
      amp: 0.45,
      phase: 4.5,
    },
  ]
  for (let i = 0; i < count; i += 1) {
    const ratio = i / Math.max(1, count - 1)
    let energy = 0.05
    for (const pk of peakCenters) {
      const d = (ratio - pk.pos) / pk.width
      const pulse = 0.58 + 0.42 * Math.sin(t * 1.65 + pk.phase)
      energy += pk.amp * pulse * Math.exp(-(d * d) * 0.9)
    }
    const clamped = Math.max(0.03, Math.min(0.92, energy))
    const prev = target[i] ?? 0
    target[i] = prev * 0.72 + clamped * 0.28
  }
}
