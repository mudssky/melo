import { songStreamUrl } from '@/api/library'

/**
 * 浏览器本地播放控制器：单一 HTMLAudioElement，在用户浏览器解码出声。
 *
 * 关键不变量：
 * - 点播/切歌必须避免「play() 进行中又 pause()/load()」竞态（会报
 *   "The play() request was interrupted by a call to pause()"）
 * - 用 playEpoch 取消过期的异步 play；同 songId 不重复 load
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
  private lastPlayError: string | null = null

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
      this.lastPlayError = null
      this.wantPlaying = true
      this.emitPlaying(true)
    } catch (error) {
      if (epoch !== this.playEpoch) {
        return
      }
      if (LocalAudioController.isInterruptError(error)) {
        // 被更新的 load/pause 打断：若仍 wantPlaying 且 epoch 有效，由调用方重试
        throw error
      }
      const message =
        error instanceof Error
          ? error.message
          : '浏览器拒绝播放（可能被自动播放策略拦截）'
      this.lastPlayError = message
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
    })
    audio.addEventListener('pause', () => {
      this.emitPlaying(false)
    })
    audio.addEventListener('ended', () => {
      this.wantPlaying = false
      this.emitPlaying(false)
    })
    audio.addEventListener('error', () => {
      const code = audio.error?.code
      this.lastPlayError =
        code != null ? `音频加载失败（MediaError ${code}）` : '音频加载失败'
      this.emitPlaying(false)
    })
    this.audio = audio
    return audio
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
   * @returns 是否更换了 src
   */
  bindSong(songId: number): boolean {
    const audio = this.ensureAudio()
    const src = songStreamUrl(songId)
    if (this.loadedSongId === songId && this.loadedSrc === src && audio.src) {
      return false
    }
    // 换源会隐式打断旧 play；先抬 epoch 避免旧 promise 报错冒泡成失败状态
    this.playEpoch += 1
    this.loadedSongId = songId
    this.loadedSrc = src
    audio.src = src
    audio.load()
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
        // 非打断错误已在 playInternal 记录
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

    // 最多重试一次：应对换源后的 interrupt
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
   * 最近播放错误。
   *
   * @returns 文案或 null
   */
  getLastPlayError(): string | null {
    return this.lastPlayError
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
   * 释放（测试）。
   *
   * @returns 无
   */
  dispose(): void {
    this.wantPlaying = false
    this.playEpoch += 1
    if (this.audio) {
      this.audio.pause()
      this.audio.removeAttribute('src')
      this.audio.load()
    }
    this.audio = null
    this.loadedSongId = null
    this.loadedSrc = null
    this.lastPlayError = null
    this.positionListeners.clear()
    this.playingListeners.clear()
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
