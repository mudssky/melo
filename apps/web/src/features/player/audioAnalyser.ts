/**
 * 统一实时频谱采样抽象层（供沉浸播放页 Canvas 频谱及其他音频动效消费）：
 * - `'tauri-native'`：桌面端内嵌纯 Rust 引擎（`outputTarget === 'desktop-native'`），
 *   仅在至少一个可视化组件挂载且 `document.visibilityState === 'visible'` 时通过 Tauri `Channel`
 *   订阅真实 `realfft` 频谱帧；隐藏、卸载或切换出声通道立即停推释放后台计算；
 * - `'web-audio'`：浏览器 `<audio>` 播放（`outputTarget === 'browser'`），
 *   惰性建立 `{ latencyHint: 'playback' }` `AudioContext` + `AnalyserNode` 并执行对数频带映射与 AGC；
 * - `'fallback'`：远端主机扬声器遥控（`outputTarget === 'remote-daemon'`）或非桌面兜底，
 *   提供平滑多峰律动占位且暂停时平滑落底，不触碰 Tauri `Channel` 或 `AudioContext`。
 */

import { isTauriDesktop } from '../../api/client'
import {
  type DesktopSpectrumFrame,
  setDesktopSpectrumActive,
  subscribeDesktopSpectrum,
} from '../../desktop/bridge'
import type { OutputTarget } from './playerStore'

export type SpectrumSourceKind = 'tauri-native' | 'web-audio' | 'fallback'

export interface SpectrumMetrics {
  /** 左声道归一化 RMS（`0..=1`）。 */
  rmsLeft: number
  /** 右声道归一化 RMS（`0..=1`）。 */
  rmsRight: number
  /** 窗口峰值分贝（dBFS，`-96..=0`）。 */
  peakDb: number
  /** 低频段综合能量（`0..=1`）。 */
  bassEnergy: number
}

export interface SpectrumSource {
  /** 当前实际生效的频谱数据来源类型。 */
  readonly kind: SpectrumSourceKind
  /** 采样归一化频谱到 `target`（`0..=1`，支持任意柱数插值）。 */
  sample(target: Float32Array, isPlaying: boolean, timeMs: number): void
  /** 读取当前帧附带的实时电平与低频能量指标。 */
  getMetrics(): SpectrumMetrics
  /** 释放本次可视化挂载引用（幂等；引用计数归零时立即停推原生通道）。 */
  dispose(): void
}

/** 原生 Tauri 频谱通道传输适配器（便于单测注入模拟传输层）。 */
export interface NativeSpectrumTransport {
  isAvailable: () => boolean
  subscribe: (
    onFrame: (frame: DesktopSpectrumFrame) => void,
  ) => Promise<() => void>
  setActive: (active: boolean) => Promise<void>
}

interface AnalyserBinding {
  audioEl: HTMLAudioElement
  context: AudioContext
  analyser: AnalyserNode
  sourceNode: AudioNode
  buffer: Uint8Array<ArrayBuffer>
}

const DEFAULT_METRICS: SpectrumMetrics = {
  rmsLeft: 0,
  rmsRight: 0,
  peakDb: -96,
  bassEnergy: 0,
}

const DEFAULT_NATIVE_TRANSPORT: NativeSpectrumTransport = {
  isAvailable: () => isTauriDesktop(),
  subscribe: (onFrame) => subscribeDesktopSpectrum(onFrame),
  setActive: (active) => setDesktopSpectrumActive(active),
}

let currentAudioElement: HTMLAudioElement | null = null
let currentStreamOffsetGetter: (() => number) | null = null
let binding: AnalyserBinding | null = null
let runningAgcPeak = 0.55
let scrollYieldUntilMs = 0

let nativeTransport: NativeSpectrumTransport = DEFAULT_NATIVE_TRANSPORT
let nativeConsumerCount = 0
let nativeSubscriptionSeq = 0
let nativeUnsubscribe: (() => void) | null = null
let nativeSubscribing = false
let visibilityListenerAttached = false
let latestNativeFrame: DesktopSpectrumFrame | null = null
let latestNativeMetrics: SpectrumMetrics = { ...DEFAULT_METRICS }

function clampUnit(value: number | null | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return 0
  return Math.max(0, Math.min(1, value))
}

function clampPeakDb(value: number | null | undefined): number {
  if (typeof value !== 'number' || !Number.isFinite(value)) return -96
  return Math.max(-96, Math.min(0, value))
}

function isDocumentVisible(): boolean {
  if (typeof document === 'undefined') return true
  return document.visibilityState === 'visible'
}

function handleVisibilityChange(): void {
  reconcileNativeSpectrumSubscription()
}

function attachVisibilityListener(): void {
  if (visibilityListenerAttached || typeof document === 'undefined') return
  document.addEventListener('visibilitychange', handleVisibilityChange)
  visibilityListenerAttached = true
}

function detachVisibilityListener(): void {
  if (!visibilityListenerAttached || typeof document === 'undefined') return
  document.removeEventListener('visibilitychange', handleVisibilityChange)
  visibilityListenerAttached = false
}

function teardownNativeSubscription(clearFrame: boolean): void {
  nativeSubscriptionSeq += 1
  const wasActive = nativeUnsubscribe !== null || nativeSubscribing
  nativeSubscribing = false
  if (nativeUnsubscribe) {
    const unsub = nativeUnsubscribe
    nativeUnsubscribe = null
    try {
      unsub()
    } catch {
      // 忽略通道已关闭时的重复清理异常
    }
  } else if (wasActive && nativeTransport.isAvailable()) {
    void nativeTransport.setActive(false).catch(() => {})
  }
  if (clearFrame) {
    latestNativeFrame = null
    latestNativeMetrics = { ...DEFAULT_METRICS }
  }
}

/**
 * 依据「当前挂载的可视化订阅数 + 页面可见性 + 桌面端能力」自动对账原生 Tauri `Channel` 订阅状态：
 * - 满足全部条件时惰性建立唯一共享 `Channel`；
 * - 任意条件不满足（隐藏、卸载、切离原生模式）立即销毁订阅并通知 Rust 侧停推。
 */
function reconcileNativeSpectrumSubscription(): void {
  const shouldSubscribe =
    nativeConsumerCount > 0 &&
    isDocumentVisible() &&
    nativeTransport.isAvailable()

  if (!shouldSubscribe) {
    teardownNativeSubscription(nativeConsumerCount === 0)
    return
  }

  if (nativeUnsubscribe !== null || nativeSubscribing) {
    return
  }

  const seq = ++nativeSubscriptionSeq
  nativeSubscribing = true

  void nativeTransport
    .subscribe((frame) => {
      if (seq !== nativeSubscriptionSeq) return
      latestNativeFrame = frame
      latestNativeMetrics = {
        rmsLeft: clampUnit(frame.rms_left),
        rmsRight: clampUnit(frame.rms_right),
        peakDb: clampPeakDb(frame.peak_db),
        bassEnergy: clampUnit(frame.bass_energy),
      }
    })
    .then((unsub) => {
      if (seq !== nativeSubscriptionSeq) {
        try {
          unsub()
        } catch {
          // 忽略过期订阅清理异常
        }
        return
      }
      nativeSubscribing = false
      nativeUnsubscribe = unsub
    })
    .catch(() => {
      if (seq === nativeSubscriptionSeq) {
        nativeSubscribing = false
      }
    })
}

/**
 * 根据当前出声通道与桌面端环境解析应采用的统一频谱源类型。
 *
 * # 参数
 * - `outputTarget`：播放器当前出声通道（`'desktop-native'` / `'browser'` / `'remote-daemon'`）
 * - `desktopAvailable`：当前是否处于 Tauri 桌面端（默认实时检测）
 *
 * # 返回值
 * - `SpectrumSourceKind`：解析后的频谱来源模式
 */
export function resolveSpectrumSourceKind(
  outputTarget: OutputTarget,
  desktopAvailable: boolean = nativeTransport.isAvailable(),
): SpectrumSourceKind {
  if (outputTarget === 'desktop-native') {
    return desktopAvailable ? 'tauri-native' : 'fallback'
  }
  if (outputTarget === 'browser') {
    return 'web-audio'
  }
  return 'fallback'
}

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
 * - `fallbackSeconds`：未加载本地 `<audio>` 或原生/远端模式时的回退秒数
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

/** 仅用于单测注入模拟 Tauri 频谱通道传输层（传 `null` 恢复默认实现）。 */
export function setNativeSpectrumTransportForTest(
  transport: NativeSpectrumTransport | null,
): void {
  teardownNativeSubscription(true)
  nativeTransport = transport ?? DEFAULT_NATIVE_TRANSPORT
}

/** 仅用于单测观测原生频谱订阅引用计数与运行状态。 */
export function getNativeSpectrumDebugStateForTest(): {
  consumerCount: number
  subscribed: boolean
  pendingSubscribe: boolean
} {
  return {
    consumerCount: nativeConsumerCount,
    subscribed: nativeUnsubscribe !== null,
    pendingSubscribe: nativeSubscribing,
  }
}

/** 仅用于单测重置模块级频谱绑定与原生订阅状态。 */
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

  nativeConsumerCount = 0
  detachVisibilityListener()
  teardownNativeSubscription(true)
  nativeTransport = DEFAULT_NATIVE_TRANSPORT
}

/**
 * 惰性建立并恢复 Web Audio `AnalyserNode` 链路：
 * - 统一采用 `{ latencyHint: 'playback' }` 大缓冲 + `GainNode` 25ms 软淡入接入真实 FFT 频谱，
 *   兼顾全平台（macOS / Windows / Linux）真实音频驱动与平滑起播。
 */
export function ensureAnalyserBinding(): AnalyserBinding | null {
  if (!currentAudioElement || typeof window === 'undefined') return null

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

function decayTargetBars(target: Float32Array): void {
  for (let i = 0; i < target.length; i += 1) {
    const next = (target[i] ?? 0) * 0.85
    target[i] = next < 1e-3 ? 0 : next
  }
}

function sampleFallbackSpectrum(
  target: Float32Array,
  isPlaying: boolean,
  timeMs: number,
): void {
  const count = target.length
  if (count === 0) return
  if (!isPlaying) {
    decayTargetBars(target)
    return
  }

  // 远端主机出声或受限环境下的轻柔多峰律动占位（3~4 个错落波峰）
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

function sampleNativeSpectrum(target: Float32Array, isPlaying: boolean): void {
  const count = target.length
  if (count === 0) return

  const frame = latestNativeFrame
  if (!isPlaying || !frame?.is_playing || frame.bars.length === 0) {
    decayTargetBars(target)
    return
  }

  const src = frame.bars
  const srcLen = src.length
  for (let i = 0; i < count; i += 1) {
    const pos = count > 1 ? (i / (count - 1)) * (srcLen - 1) : 0
    const lo = Math.floor(pos)
    const hi = Math.min(srcLen - 1, lo + 1)
    const frac = pos - lo
    const interpolated = (src[lo] ?? 0) * (1 - frac) + (src[hi] ?? 0) * frac
    const nextVal = clampUnit(interpolated)
    const prevVal = target[i] ?? 0
    // 快升慢降阻尼：在 ~50fps 推送与 60/120fps 渲染之间保持丝滑瞬态响应
    const alpha = nextVal > prevVal ? 0.62 : 0.22
    const smoothed = prevVal + (nextVal - prevVal) * alpha
    target[i] = smoothed < 1e-4 ? 0 : smoothed
  }
}

function sampleWebAudioSpectrum(
  target: Float32Array,
  isPlaying: boolean,
  timeMs: number,
): void {
  const count = target.length
  if (count === 0) return

  if (!isPlaying) {
    decayTargetBars(target)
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

  sampleFallbackSpectrum(target, true, timeMs)
}

/**
 * 获取一个受生命周期管理的统一频谱源句柄（按当前出声通道自动路由到原生 FFT / Web Audio / 降级占位）。
 *
 * - 当解析为 `'tauri-native'` 时，自动维护全局引用计数与 `document.visibilitychange` 监听，
 *   仅在存在挂载消费者且窗口可见时才保持 Tauri `Channel` 活跃；
 * - 卸载或切换通道时务必调用返回句柄的 `dispose()` 释放订阅。
 *
 * # 参数
 * - `outputTarget`：当前出声通道
 *
 * # 返回值
 * - `SpectrumSource`：统一频谱采样与清理句柄
 */
export function acquireSpectrumSource(
  outputTarget: OutputTarget,
): SpectrumSource {
  const kind = resolveSpectrumSourceKind(outputTarget)
  let disposed = false

  if (kind === 'tauri-native') {
    nativeConsumerCount += 1
    attachVisibilityListener()
    reconcileNativeSpectrumSubscription()
  }

  return {
    kind,
    sample(target: Float32Array, isPlaying: boolean, timeMs: number): void {
      if (disposed) {
        decayTargetBars(target)
        return
      }
      if (kind === 'tauri-native') {
        sampleNativeSpectrum(target, isPlaying)
      } else if (kind === 'web-audio') {
        sampleWebAudioSpectrum(target, isPlaying, timeMs)
      } else {
        sampleFallbackSpectrum(target, isPlaying, timeMs)
      }
    },
    getMetrics(): SpectrumMetrics {
      if (kind === 'tauri-native' && !disposed) {
        return { ...latestNativeMetrics }
      }
      return { ...DEFAULT_METRICS }
    },
    dispose(): void {
      if (disposed) return
      disposed = true
      if (kind === 'tauri-native') {
        nativeConsumerCount = Math.max(0, nativeConsumerCount - 1)
        if (nativeConsumerCount === 0) {
          detachVisibilityListener()
        }
        reconcileNativeSpectrumSubscription()
      }
    },
  }
}

/**
 * 采样当前音频频谱并归一化到 `0..=1` 区间填充进 `target`（支持任意柱数）。
 *
 * 为兼容旧调用方保留；新可视化组件请优先使用 [`acquireSpectrumSource`] 以获得自动可见性与卸载门控。
 *
 * # 参数
 * - `target`：输出数组（长度即频谱采样点数）
 * - `isPlaying`：当前是否处于播放中
 * - `timeMs`：当前帧时间戳
 * - `outputTarget`：可选出声通道（默认 `'browser'`）
 *
 * # 返回值
 * - 无
 */
export function sampleNormalizedSpectrum(
  target: Float32Array,
  isPlaying: boolean,
  timeMs: number,
  outputTarget: OutputTarget = 'browser',
): void {
  const kind = resolveSpectrumSourceKind(outputTarget)
  if (kind === 'tauri-native') {
    sampleNativeSpectrum(target, isPlaying)
  } else if (kind === 'web-audio') {
    sampleWebAudioSpectrum(target, isPlaying, timeMs)
  } else {
    sampleFallbackSpectrum(target, isPlaying, timeMs)
  }
}
