import { songStreamUrl } from '@/api/library'

/** load 失败自动重试延迟（毫秒）；仅错误路径触发。 */
export const STREAM_RETRY_DELAYS_MS = [200, 1_000, 3_000] as const

/** 最大自动重试次数（与 delays 长度一致）。 */
export const STREAM_RETRY_MAX = STREAM_RETRY_DELAYS_MS.length

/** stream 加载阶段（UI / 测试）。 */
export type StreamLoadPhase = 'idle' | 'loading' | 'retrying' | 'failed' | 'ok'

/** 失败分类。 */
export type StreamFailureKind = 'auth' | 'not_found' | 'retryable' | 'fatal'

/**
 * HTTP 状态是否应自动重试。
 *
 * @param status HTTP 状态码
 * @returns 可重试
 */
export function isHttpStatusRetryable(status: number): boolean {
  if (status === 401 || status === 403 || status === 404) {
    return false
  }
  if (status >= 500 && status < 600) {
    return true
  }
  // 408/429 等瞬时
  return status === 408 || status === 429 || status === 0
}

/**
 * MediaError.code 是否倾向可重试。
 *
 * @param code MediaError code
 * @returns 可重试
 */
export function isMediaErrorRetryable(
  code: number | undefined | null,
): boolean {
  // 1 ABORTED · 2 NETWORK · 3 DECODE 可试；4 SRC_NOT_SUPPORTED 多半源/鉴权问题
  if (code == null) {
    return true
  }
  return code === 1 || code === 2 || code === 3
}

/**
 * 将 HTTP 状态映射为失败种类。
 *
 * @param status HTTP 状态
 * @returns 种类
 */
export function streamFailureKindFromStatus(status: number): StreamFailureKind {
  if (status === 401 || status === 403) {
    return 'auth'
  }
  if (status === 404) {
    return 'not_found'
  }
  if (isHttpStatusRetryable(status)) {
    return 'retryable'
  }
  return 'fatal'
}

/**
 * 探测 stream URL 的 HTTP 状态（仅错误路径调用；Range 0-0 减流量）。
 *
 * @param src 完整 stream URL（可含 token）
 * @param fetchImpl 可注入的 fetch
 * @returns 状态码；网络失败返回 0
 */
export async function probeStreamStatus(
  src: string,
  fetchImpl: typeof fetch = fetch,
): Promise<number> {
  try {
    const response = await fetchImpl(src, {
      method: 'GET',
      headers: {
        Range: 'bytes=0-0',
      },
    })
    return response.status
  } catch {
    return 0
  }
}

/**
 * 浏览器本地播放控制器：单一 HTMLAudioElement，在用户浏览器解码出声。
 *
 * 关键不变量：
 * - 点播/切歌必须避免「play() 进行中又 pause()/load()」竞态
 * - 用 playEpoch 取消过期的异步 play；同 songId 不重复 load
 * - stream 失败：有限次指数退避；401/403/404 不盲重试
 * - 不修改系统音量；仅跟随 UI 下发的 volume/mute
 */
export class LocalAudioController {
  private audio: HTMLAudioElement | null = null
  private loadedSongId: number | null = null
  private loadedSrc: string | null = null
  /** 递增则作废进行中的 play/load 异步链。 */
  private playEpoch = 0
  /** 用户希望出声（点播/切歌/按下播放），供 effect 决定是否 autoplay。 */
  private wantPlaying = false
  private positionListeners = new Set<(seconds: number) => void>()
  private playingListeners = new Set<(playing: boolean) => void>()
  private streamErrorListeners = new Set<(message: string | null) => void>()
  private streamPhaseListeners = new Set<(phase: StreamLoadPhase) => void>()
  private lastPlayError: string | null = null
  private streamPhase: StreamLoadPhase = 'idle'
  private streamAttempt = 0
  private retryTimer: ReturnType<typeof setTimeout> | null = null
  /** 避免 dispose/换源时的 error 事件误触发重试。 */
  private ignoreMediaError = false

  /**
   * 判断错误是否为 play/load 打断类（可安全忽略或重试）。
   *
   * @param error 未知错误
   * @returns 是否打断类
   */
  private static isInterruptError(error: unknown): boolean {
    const message =
      error instanceof Error
        ? error.message
        : typeof error === 'string'
          ? error
          : ''
    return (
      /interrupted by a call to pause/i.test(message) ||
      /interrupted by a new load request/i.test(message)
    )
  }

  /**
   * 清除自动重试定时器。
   *
   * @returns 无
   */
  private clearRetryTimer(): void {
    if (this.retryTimer != null) {
      clearTimeout(this.retryTimer)
      this.retryTimer = null
    }
  }

  /**
   * 设置 stream 阶段并广播。
   *
   * @param phase 阶段
   * @returns 无
   */
  private setStreamPhase(phase: StreamLoadPhase): void {
    this.streamPhase = phase
    for (const listener of this.streamPhaseListeners) {
      listener(phase)
    }
  }

  /**
   * 设置 stream/播放错误文案并广播。
   *
   * @param message 文案或 null
   * @returns 无
   */
  private setStreamError(message: string | null): void {
    this.lastPlayError = message
    for (const listener of this.streamErrorListeners) {
      listener(message)
    }
  }

  /**
   * 触发 play；可选择吞掉打断类错误。
   *
   * @param audio 元素
   * @param epoch 发起时的 epoch
   * @returns Promise
   */
  private async playInternal(
    audio: HTMLAudioElement,
    epoch: number,
  ): Promise<void> {
    if (epoch !== this.playEpoch) {
      return
    }
    try {
      const result = audio.play() as Promise<void> | undefined
      if (result != null && typeof result.then === 'function') {
        await result
      }
      if (epoch !== this.playEpoch) {
        return
      }
      this.setStreamError(null)
      this.setStreamPhase('ok')
      this.streamAttempt = 0
      this.wantPlaying = true
      this.emitPlaying(true)
    } catch (error) {
      if (epoch !== this.playEpoch) {
        return
      }
      if (LocalAudioController.isInterruptError(error)) {
        throw error
      }
      const message =
        error instanceof Error
          ? error.message
          : '浏览器拒绝播放（可能被自动播放策略拦截）'
      this.setStreamError(message)
      this.emitPlaying(false)
      throw error instanceof Error ? error : new Error(message)
    }
  }

  /**
   * 确保 audio 已创建。
   *
   * @returns HTMLAudioElement
   */
  ensureAudio(): HTMLAudioElement {
    if (this.audio) {
      return this.audio
    }
    const audio = new Audio()
    audio.preload = 'auto'
    audio.addEventListener('timeupdate', () => {
      this.emitPosition()
    })
    audio.addEventListener('play', () => {
      this.emitPlaying(true)
    })
    audio.addEventListener('playing', () => {
      this.emitPlaying(true)
      this.setStreamPhase('ok')
      this.setStreamError(null)
      this.streamAttempt = 0
      this.clearRetryTimer()
    })
    audio.addEventListener('canplay', () => {
      if (this.streamPhase === 'loading' || this.streamPhase === 'retrying') {
        // 可播放即清失败态；是否 autoplay 由 wantPlaying 决定
        this.setStreamError(null)
      }
    })
    audio.addEventListener('pause', () => {
      this.emitPlaying(false)
    })
    audio.addEventListener('ended', () => {
      this.wantPlaying = false
      this.emitPlaying(false)
    })
    audio.addEventListener('error', () => {
      void this.onMediaError()
    })
    this.audio = audio
    return audio
  }

  /**
   * media error：分类 → 退避重试或失败。
   *
   * @returns Promise
   */
  private async onMediaError(): Promise<void> {
    if (this.ignoreMediaError) {
      return
    }
    const audio = this.audio
    if (!audio) {
      return
    }
    const code = audio.error?.code
    const src = this.loadedSrc
    const songId = this.loadedSongId
    const baseMessage =
      code != null ? `音频加载失败（MediaError ${code}）` : '音频加载失败'

    // 错误路径探测 HTTP，避免 401 风暴
    let kind: StreamFailureKind = isMediaErrorRetryable(code)
      ? 'retryable'
      : 'fatal'
    if (src) {
      const status = await probeStreamStatus(src)
      if (status > 0) {
        kind = streamFailureKindFromStatus(status)
        if (kind === 'auth') {
          this.failStream('鉴权失败，请检查 API token（401/403）')
          return
        }
        if (kind === 'not_found') {
          this.failStream('音频不存在或无法访问（404）')
          return
        }
      }
    }

    if (kind !== 'retryable' || !isMediaErrorRetryable(code)) {
      this.failStream(baseMessage)
      return
    }

    if (this.streamAttempt >= STREAM_RETRY_MAX || songId == null) {
      this.failStream(`${baseMessage}（已重试 ${this.streamAttempt} 次）`)
      return
    }

    const delay = STREAM_RETRY_DELAYS_MS[this.streamAttempt] ?? 3_000
    this.streamAttempt += 1
    this.setStreamPhase('retrying')
    this.setStreamError(
      `${baseMessage}，正在重试（${this.streamAttempt}/${STREAM_RETRY_MAX}）…`,
    )
    this.clearRetryTimer()
    const epoch = this.playEpoch
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null
      if (epoch !== this.playEpoch || this.loadedSongId !== songId) {
        return
      }
      this.reloadCurrent(true)
    }, delay)
  }

  /**
   * 标记 stream 最终失败。
   *
   * @param message 文案
   * @returns 无
   */
  private failStream(message: string): void {
    this.clearRetryTimer()
    this.setStreamPhase('failed')
    this.setStreamError(message)
    this.emitPlaying(false)
  }

  /**
   * 强制重新 load 当前 src（用于重试）。
   *
   * @param keepWantPlaying 是否保持出声意图并尝试 play
   * @returns 无
   */
  private reloadCurrent(keepWantPlaying: boolean): void {
    const songId = this.loadedSongId
    if (songId == null) {
      return
    }
    this.setStreamPhase(this.streamAttempt > 0 ? 'retrying' : 'loading')
    this.bindSong(songId, { force: true })
    if (keepWantPlaying && this.wantPlaying) {
      const epoch = this.playEpoch
      const audio = this.ensureAudio()
      void this.playInternal(audio, epoch).catch((error) => {
        if (LocalAudioController.isInterruptError(error)) {
          return
        }
      })
    }
  }

  /**
   * 用户手势同步阶段调用：只确保元素存在，不 pause。
   *
   * @returns 无
   */
  prepareFromUserGesture(): void {
    this.ensureAudio()
    this.wantPlaying = true
  }

  /**
   * 是否希望处于播放态。
   *
   * @returns boolean
   */
  hasPlayIntent(): boolean {
    return this.wantPlaying
  }

  /**
   * 仅绑定 stream src（必要时 load）。**不会**在已是同一 src 时重新 load。
   *
   * @param songId 歌曲 ID
   * @param options.force 强制换源重载（重试）
   * @returns 是否更换了 src / 强制重载
   */
  bindSong(songId: number, options?: { force?: boolean }): boolean {
    const audio = this.ensureAudio()
    const src = songStreamUrl(songId)
    const force = options?.force === true
    if (
      !force &&
      this.loadedSongId === songId &&
      this.loadedSrc === src &&
      audio.src
    ) {
      return false
    }

    this.clearRetryTimer()
    if (!force) {
      this.streamAttempt = 0
      this.setStreamError(null)
    }
    this.setStreamPhase('loading')

    // 换源会隐式打断旧 play；先抬 epoch 避免旧 promise 报错冒泡成失败状态
    this.playEpoch += 1
    this.loadedSongId = songId
    this.loadedSrc = src
    this.ignoreMediaError = true
    try {
      if (force) {
        audio.removeAttribute('src')
        audio.load()
      }
      audio.src = src
      audio.load()
    } finally {
      // 下一 macrotask 再接受 error，避开 removeAttribute 触发的瞬时 error
      setTimeout(() => {
        this.ignoreMediaError = false
      }, 0)
    }
    return true
  }

  /**
   * 加载歌曲；autoplay 时在同步路径 kick-off play（保留用户手势）。
   *
   * @param songId 歌曲 ID
   * @param autoplay 是否立即播放
   * @returns 无
   */
  loadSong(songId: number, autoplay = false): void {
    if (autoplay) {
      this.wantPlaying = true
    }
    this.bindSong(songId)
    if (autoplay) {
      const epoch = this.playEpoch
      const audio = this.ensureAudio()
      void this.playInternal(audio, epoch).catch((error) => {
        if (LocalAudioController.isInterruptError(error)) {
          return
        }
      })
    }
  }

  /**
   * 绑定并播放；同曲不重复 load。用于 await 之后的校正与 next/prev。
   *
   * @param songId 歌曲 ID
   * @returns Promise
   */
  async loadAndPlay(songId: number): Promise<void> {
    this.wantPlaying = true
    this.bindSong(songId)
    const epoch = this.playEpoch
    const audio = this.ensureAudio()

    try {
      await this.playInternal(audio, epoch)
    } catch (error) {
      if (
        epoch === this.playEpoch &&
        LocalAudioController.isInterruptError(error) &&
        this.wantPlaying
      ) {
        await this.playInternal(audio, this.playEpoch)
        return
      }
      throw error
    }
  }

  /**
   * 用户手动重试当前 stream（重置尝试计数）。
   *
   * @returns 无
   */
  retryLoad(): void {
    if (this.loadedSongId == null) {
      return
    }
    this.clearRetryTimer()
    this.streamAttempt = 0
    this.setStreamError(null)
    this.setStreamPhase('loading')
    const shouldPlay = this.wantPlaying
    this.reloadCurrent(shouldPlay)
  }

  /**
   * 切换播放/暂停。
   *
   * @returns Promise
   */
  async toggle(): Promise<void> {
    const audio = this.ensureAudio()
    if (audio.paused) {
      this.wantPlaying = true
      const epoch = this.playEpoch
      await this.playInternal(audio, epoch)
      return
    }
    this.wantPlaying = false
    this.playEpoch += 1
    this.clearRetryTimer()
    audio.pause()
  }

  /**
   * 播放。
   *
   * @returns Promise
   */
  async play(): Promise<void> {
    this.wantPlaying = true
    const audio = this.ensureAudio()
    const epoch = this.playEpoch
    await this.playInternal(audio, epoch)
  }

  /**
   * 暂停（用户或切到服务器模式）。
   *
   * @returns 无
   */
  pause(): void {
    this.wantPlaying = false
    this.playEpoch += 1
    this.clearRetryTimer()
    this.audio?.pause()
    this.emitPlaying(false)
  }

  /**
   * Seek 到绝对秒。
   *
   * @param seconds 目标秒
   * @returns 无
   */
  seek(seconds: number): void {
    const audio = this.ensureAudio()
    const duration = Number.isFinite(audio.duration)
      ? audio.duration
      : undefined
    const clamped =
      duration !== undefined
        ? Math.min(Math.max(0, seconds), duration)
        : Math.max(0, seconds)
    audio.currentTime = clamped
    this.emitPosition()
  }

  /**
   * 设置音量 0–100（仅本元素）。
   *
   * @param volumePercent 百分比
   * @returns 无
   */
  setVolume(volumePercent: number): void {
    const audio = this.ensureAudio()
    const clamped = Math.min(100, Math.max(0, volumePercent))
    audio.volume = clamped / 100
  }

  /**
   * 设置静音（仅本元素）。
   *
   * @param muted 是否静音
   * @returns 无
   */
  setMuted(muted: boolean): void {
    this.ensureAudio().muted = muted
  }

  /**
   * 当前进度秒。
   *
   * @returns 秒
   */
  getPosition(): number {
    return this.audio?.currentTime ?? 0
  }

  /**
   * 是否正在播放。
   *
   * @returns boolean
   */
  isPlaying(): boolean {
    return Boolean(this.audio && !this.audio.paused && !this.audio.ended)
  }

  /**
   * 已加载 songId。
   *
   * @returns id 或 null
   */
  getLoadedSongId(): number | null {
    return this.loadedSongId
  }

  /**
   * 最近播放/stream 错误。
   *
   * @returns 文案或 null
   */
  getLastPlayError(): string | null {
    return this.lastPlayError
  }

  /**
   * 当前 stream 阶段。
   *
   * @returns 阶段
   */
  getStreamPhase(): StreamLoadPhase {
    return this.streamPhase
  }

  /**
   * 当前自动重试已用次数。
   *
   * @returns 次数
   */
  getStreamAttempt(): number {
    return this.streamAttempt
  }

  /**
   * 订阅进度。
   *
   * @param listener 回调
   * @returns 取消函数
   */
  onPosition(listener: (seconds: number) => void): () => void {
    this.positionListeners.add(listener)
    return () => {
      this.positionListeners.delete(listener)
    }
  }

  /**
   * 订阅播放态。
   *
   * @param listener 回调
   * @returns 取消函数
   */
  onPlaying(listener: (playing: boolean) => void): () => void {
    this.playingListeners.add(listener)
    return () => {
      this.playingListeners.delete(listener)
    }
  }

  /**
   * 订阅 stream 错误文案。
   *
   * @param listener 回调
   * @returns 取消函数
   */
  onStreamError(listener: (message: string | null) => void): () => void {
    this.streamErrorListeners.add(listener)
    return () => {
      this.streamErrorListeners.delete(listener)
    }
  }

  /**
   * 订阅 stream 阶段。
   *
   * @param listener 回调
   * @returns 取消函数
   */
  onStreamPhase(listener: (phase: StreamLoadPhase) => void): () => void {
    this.streamPhaseListeners.add(listener)
    return () => {
      this.streamPhaseListeners.delete(listener)
    }
  }

  /**
   * 释放（测试）。
   *
   * @returns 无
   */
  dispose(): void {
    this.wantPlaying = false
    this.playEpoch += 1
    this.clearRetryTimer()
    this.ignoreMediaError = true
    if (this.audio) {
      this.audio.pause()
      this.audio.removeAttribute('src')
      this.audio.load()
    }
    this.audio = null
    this.loadedSongId = null
    this.loadedSrc = null
    this.lastPlayError = null
    this.streamPhase = 'idle'
    this.streamAttempt = 0
    this.positionListeners.clear()
    this.playingListeners.clear()
    this.streamErrorListeners.clear()
    this.streamPhaseListeners.clear()
    this.ignoreMediaError = false
  }

  /**
   * 广播进度。
   *
   * @returns 无
   */
  private emitPosition(): void {
    const seconds = this.getPosition()
    for (const listener of this.positionListeners) {
      listener(seconds)
    }
  }

  /**
   * 广播播放态。
   *
   * @param playing 是否播放
   * @returns 无
   */
  private emitPlaying(playing: boolean): void {
    for (const listener of this.playingListeners) {
      listener(playing)
    }
  }
}

/** 进程内单例。 */
export const localAudioController = new LocalAudioController()
