import { songStreamUrl } from '@/api/library'

/**
 * 浏览器本地播放控制器：持有单一 HTMLAudioElement，供 local 模式解码出声。
 *
 * 设计意图：
 * - queue / current_song 仍以 daemon 快照为权威
 * - 仅在 mode=local 时由浏览器解码；remote 时本控制器保持暂停
 * - 不改系统/应用全局音量策略，只操作自身 audio 元素
 */
export class LocalAudioController {
  private audio: HTMLAudioElement | null = null
  private loadedSongId: number | null = null
  private positionListeners = new Set<(seconds: number) => void>()
  private playingListeners = new Set<(playing: boolean) => void>()

  /**
   * 确保 audio 元素已创建并挂上事件。
   *
   * @returns HTMLAudioElement 实例
   */
  ensureAudio(): HTMLAudioElement {
    if (this.audio) {
      return this.audio
    }
    const audio = new Audio()
    audio.preload = 'metadata'
    audio.addEventListener('timeupdate', () => {
      this.emitPosition()
    })
    audio.addEventListener('play', () => {
      this.emitPlaying(true)
    })
    audio.addEventListener('pause', () => {
      this.emitPlaying(false)
    })
    audio.addEventListener('ended', () => {
      this.emitPlaying(false)
    })
    this.audio = audio
    return audio
  }

  /**
   * 加载指定歌曲的 stream 地址；同一 songId 不重复赋值。
   *
   * @param songId 歌曲 ID
   * @param autoplay 是否在 canplay 后自动播放
   * @returns 无
   */
  loadSong(songId: number, autoplay = false): void {
    const audio = this.ensureAudio()
    if (this.loadedSongId === songId && audio.src) {
      if (autoplay) {
        void audio.play().catch(() => {
          // 浏览器自动播放策略失败时保持暂停，由用户再次点击
        })
      }
      return
    }
    this.loadedSongId = songId
    audio.src = songStreamUrl(songId)
    audio.load()
    if (autoplay) {
      void audio.play().catch(() => {
        // 忽略 autoplay 拒绝
      })
    }
  }

  /**
   * 切换播放/暂停。
   *
   * @returns Promise，play() 可能因策略失败
   */
  async toggle(): Promise<void> {
    const audio = this.ensureAudio()
    if (audio.paused) {
      await audio.play()
      return
    }
    audio.pause()
  }

  /**
   * 开始播放。
   *
   * @returns Promise
   */
  async play(): Promise<void> {
    await this.ensureAudio().play()
  }

  /**
   * 暂停。
   *
   * @returns 无
   */
  pause(): void {
    this.audio?.pause()
  }

  /**
   * Seek 到绝对秒。
   *
   * @param seconds 目标秒数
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
   * 设置音量 0–100。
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
   * 设置静音。
   *
   * @param muted 是否静音
   * @returns 无
   */
  setMuted(muted: boolean): void {
    this.ensureAudio().muted = muted
  }

  /**
   * 当前进度秒数。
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
   * 当前已加载的 songId。
   *
   * @returns songId 或 null
   */
  getLoadedSongId(): number | null {
    return this.loadedSongId
  }

  /**
   * 订阅进度更新。
   *
   * @param listener 回调
   * @returns 取消订阅函数
   */
  onPosition(listener: (seconds: number) => void): () => void {
    this.positionListeners.add(listener)
    return () => {
      this.positionListeners.delete(listener)
    }
  }

  /**
   * 订阅播放态变化。
   *
   * @param listener 回调
   * @returns 取消订阅函数
   */
  onPlaying(listener: (playing: boolean) => void): () => void {
    this.playingListeners.add(listener)
    return () => {
      this.playingListeners.delete(listener)
    }
  }

  /**
   * 释放资源（测试用）。
   *
   * @returns 无
   */
  dispose(): void {
    if (this.audio) {
      this.audio.pause()
      this.audio.removeAttribute('src')
      this.audio.load()
    }
    this.audio = null
    this.loadedSongId = null
    this.positionListeners.clear()
    this.playingListeners.clear()
  }

  /**
   * 向监听者广播进度。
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
   * 向监听者广播播放态。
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

/** 进程内单例，PlayerBar 与命令函数共享。 */
export const localAudioController = new LocalAudioController()
