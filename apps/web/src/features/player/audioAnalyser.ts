/**
 * Web Audio API 实时频谱采样桥（供沉浸播放页 Canvas 音频频谱使用）：
 * - 仅在频谱实际激活时才惰性创建 `AudioContext` 与 `AnalyserNode`；
 * - 同一 `<audio>` 元素只会创建一次 `MediaElementAudioSourceNode`，避免浏览器重复绑定报错；
 * - 若受限环境无法接入 Web Audio，提供平滑的降级节拍波形，绝不阻塞或静音原音频播放。
 */

interface AnalyserBinding {
  audioEl: HTMLAudioElement
  context: AudioContext
  analyser: AnalyserNode
  buffer: Uint8Array<ArrayBuffer>
}

let currentAudioElement: HTMLAudioElement | null = null
let currentStreamOffsetGetter: (() => number) | null = null
let binding: AnalyserBinding | null = null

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
 * 惰性建立并恢复 Web Audio `AnalyserNode` 链路。
 */
function ensureAnalyserBinding(): AnalyserBinding | null {
  if (!currentAudioElement || typeof window === 'undefined') return null
  if (binding && binding.audioEl === currentAudioElement) {
    if (binding.context.state === 'suspended') {
      void binding.context.resume().catch(() => {})
    }
    return binding
  }

  const AudioCtx =
    window.AudioContext ||
    (window as unknown as { webkitAudioContext?: typeof AudioContext })
      .webkitAudioContext
  if (!AudioCtx) return null

  try {
    const context = new AudioCtx()
    const source = context.createMediaElementSource(currentAudioElement)
    const analyser = context.createAnalyser()
    analyser.fftSize = 256
    analyser.smoothingTimeConstant = 0.82
    source.connect(analyser)
    analyser.connect(context.destination)
    const buffer = new Uint8Array(new ArrayBuffer(analyser.frequencyBinCount))
    binding = {
      audioEl: currentAudioElement,
      context,
      analyser,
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
 * - `timeMs`：当前帧时间戳（用于 Daemon 模式或极少数受限环境平滑柔和呼吸）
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
      target[i] = (target[i] ?? 0) * 0.86
    }
    return
  }

  const active = ensureAnalyserBinding()
  if (active) {
    active.analyser.getByteFrequencyData(active.buffer)
    // 人耳敏感的音乐能量主要集中在低中频（前 72% FFT bin）
    const usableBins = Math.max(1, Math.floor(active.buffer.length * 0.72))
    let energySum = 0
    for (let i = 0; i < usableBins; i += 1) {
      energySum += active.buffer[i] ?? 0
    }
    if (energySum > 0) {
      for (let i = 0; i < count; i += 1) {
        const start = Math.floor((i / count) * usableBins)
        const end = Math.max(
          start + 1,
          Math.floor(((i + 1) / count) * usableBins),
        )
        let peak = 0
        for (let b = start; b < end; b += 1) {
          const v = active.buffer[b] ?? 0
          if (v > peak) peak = v
        }
        const normalized = (peak / 255) ** 1.15
        const prev = target[i] ?? 0
        target[i] = prev * 0.45 + normalized * 0.55
      }
      return
    }
  }

  // Daemon 远端出声或刚起播首帧尚未产出频谱时的温和呼吸占位
  const t = timeMs * 0.0024
  for (let i = 0; i < count; i += 1) {
    const ratio = i / Math.max(1, count - 1)
    const env = Math.sin(ratio * Math.PI)
    const wave =
      0.24 +
      0.16 * Math.sin(t * 1.4 + ratio * 7.5) +
      0.12 * Math.cos(t * 2.1 - ratio * 11.2)
    const next = Math.max(0.04, Math.min(0.85, wave * (0.45 + env * 0.75)))
    const prev = target[i] ?? 0
    target[i] = prev * 0.7 + next * 0.3
  }
}
