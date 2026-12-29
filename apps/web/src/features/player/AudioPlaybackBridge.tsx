import { useEffect, useRef } from 'react'
import {
  buildSongArtworkUrl,
  buildSongStreamUrl,
  createApiClient,
  ensureMediaTicket,
  getApiToken,
  unwrapApiData,
} from '../../api/client'
import { usePlayerStore } from './playerStore'

/**
 * 双通道音频播放桥接器（零 DOM 视觉输出）：
 * - `browser` 模式（Web 浏览器默认）：直接驱动前端 `<audio>` 播放 `/api/library/songs/{id}/stream`（支持 HTTP Range 拖动与前端本机出声）；
 * - `daemon` 模式（Tauri 桌面端默认 / Web 远程遥控可选）：通过 v2 HTTP API 驱动本机纯 Rust 音频引擎并同步播放进度。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`：隐藏的 `<audio>` 宿主元素
 */
export function AudioPlaybackBridge() {
  const audioRef = useRef<HTMLAudioElement | null>(null)
  const loadedSongIdRef = useRef<number | null>(null)
  const loadedQualityRef = useRef<string | null>(null)
  const lastSeekSeqRef = useRef<number>(0)

  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const volume = usePlayerStore((s) => s.volume)
  const muted = usePlayerStore((s) => s.muted)
  const seekRequest = usePlayerStore((s) => s.seekRequest)
  const syncClock = usePlayerStore((s) => s.syncClock)
  const setPlaying = usePlayerStore((s) => s.setPlaying)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)

  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  // 1. 浏览器原生 <audio> 切歌与播停同步
  useEffect(() => {
    const el = audioRef.current
    if (!el) return

    if (outputTarget !== 'browser') {
      el.pause()
      loadedSongIdRef.current = null
      loadedQualityRef.current = null
      return
    }

    if (!currentTrack) {
      el.pause()
      el.removeAttribute('src')
      loadedSongIdRef.current = null
      loadedQualityRef.current = null
      return
    }

    let cancelled = false
    let retried = false
    const syncAudio = async (refresh = false) => {
      const sameTrack = loadedSongIdRef.current === currentTrack.id
      const qualityChanged =
        sameTrack && loadedQualityRef.current !== streamQuality
      if (refresh || !sameTrack || qualityChanged) {
        // 同一首歌中途切音质档位或刷新票据时，保留当前播放进度平滑续播
        const position = refresh || qualityChanged ? el.currentTime : 0
        if (getApiToken()) await ensureMediaTicket(refresh)
        if (cancelled) return
        el.src = buildSongStreamUrl(currentTrack.id, streamQuality)
        el.load()
        if (position > 0) el.currentTime = position
        loadedSongIdRef.current = currentTrack.id
        loadedQualityRef.current = streamQuality
      }
      if (isPlaying) await el.play()
      else el.pause()
    }
    const failed = () => {
      if (cancelled) return
      // 长音轨或暂停后继续播放可能触发旧 URL 的 Range 请求；只重试一次。
      if (el.error && getApiToken() && !retried) {
        retried = true
        void syncAudio(true).catch(() => {
          if (!cancelled) setPlaying(false)
        })
      } else if (!retried) {
        setPlaying(false)
      }
    }
    el.addEventListener('error', failed)
    void syncAudio().catch(failed)
    return () => {
      cancelled = true
      el.removeEventListener('error', failed)
    }
  }, [outputTarget, streamQuality, currentTrack, isPlaying, setPlaying])

  // 2. 音量与静音同步
  useEffect(() => {
    const el = audioRef.current
    if (outputTarget === 'browser') {
      if (el) {
        el.volume = Math.max(0, Math.min(1, volume / 100))
        el.muted = muted
      }
      return
    }

    const api = createApiClient()
    void api.POST('/api/player/volume', { body: { volume_percent: volume } })
    if (muted) {
      void api.POST('/api/player/mute')
    } else {
      void api.POST('/api/player/unmute')
    }
  }, [outputTarget, volume, muted])

  // 3. 显式 Seek 同步
  useEffect(() => {
    if (!seekRequest || seekRequest.seq === lastSeekSeqRef.current) return
    lastSeekSeqRef.current = seekRequest.seq

    if (outputTarget === 'browser') {
      const el = audioRef.current
      if (el && Number.isFinite(seekRequest.seconds)) {
        el.currentTime = seekRequest.seconds
      }
      return
    }

    const api = createApiClient()
    void api.POST('/api/player/seek', {
      body: { target: String(Math.max(0, Math.floor(seekRequest.seconds))) },
    })
  }, [outputTarget, seekRequest])

  // 4. Daemon 遥控模式：将曲目切歌与播停下发给纯 Rust 音频引擎
  useEffect(() => {
    if (outputTarget !== 'daemon' || !currentTrack) return
    const api = createApiClient()
    let cancelled = false

    const syncDaemonTrack = async () => {
      if (loadedSongIdRef.current !== currentTrack.id) {
        loadedSongIdRef.current = currentTrack.id
        try {
          const detailResp = await api.GET('/api/library/songs/{id}', {
            params: { path: { id: currentTrack.id } },
          })
          const detail = unwrapApiData(detailResp)
          await api.POST('/api/queue/clear')
          await api.POST('/api/queue/add', {
            body: {
              items: [
                {
                  song_id: detail.id,
                  title: detail.title,
                  path: detail.path,
                  duration_seconds: detail.duration_seconds ?? null,
                },
              ],
            },
          })
          if (!cancelled) {
            await api.POST('/api/queue/play', { body: { index: 0 } })
          }
        } catch {
          if (!cancelled) setPlaying(false)
        }
        return
      }
      if (isPlaying) {
        await api.POST('/api/player/play')
      } else {
        await api.POST('/api/player/pause')
      }
    }

    void syncDaemonTrack()
    return () => {
      cancelled = true
    }
  }, [outputTarget, currentTrack, isPlaying, setPlaying])

  // 5. Daemon 遥控模式进度轮询（保证沉浸歌词平滑滚动）
  useEffect(() => {
    if (outputTarget !== 'daemon' || !isPlaying) return
    const api = createApiClient()
    const timer = window.setInterval(async () => {
      const resp = await api.GET('/api/player/status')
      const snap = resp.data?.data
      if (snap && snap.position_seconds != null) {
        syncClock(
          snap.position_seconds,
          snap.current_song?.duration_seconds ?? undefined,
        )
      }
    }, 500)
    return () => window.clearInterval(timer)
  }, [outputTarget, isPlaying, syncClock])

  // 6. Media Session API：接入手机锁屏封面、控制中心进度条与蓝牙耳机/车载切歌
  useEffect(() => {
    if (typeof navigator === 'undefined' || !('mediaSession' in navigator)) {
      return
    }
    const ms = navigator.mediaSession
    if (!currentTrack) {
      ms.metadata = null
      ms.playbackState = 'none'
      return
    }

    if (typeof MediaMetadata !== 'undefined') {
      const thumbUrl = buildSongArtworkUrl(currentTrack.id, 'thumb')
      const fullUrl = buildSongArtworkUrl(currentTrack.id, 'full')
      ms.metadata = new MediaMetadata({
        title: currentTrack.title,
        artist: currentTrack.artist,
        album: currentTrack.album ?? 'Melo',
        artwork: [
          { src: thumbUrl, sizes: '256x256' },
          { src: fullUrl, sizes: '512x512' },
        ],
      })
    }
    ms.playbackState = isPlaying ? 'playing' : 'paused'

    const safeSetHandler = (
      action: MediaSessionAction,
      handler: MediaSessionActionHandler | null,
    ) => {
      try {
        ms.setActionHandler(action, handler)
      } catch {
        // 部分浏览器不支持特定 action（如 seekto），静默降级即可
      }
    }

    safeSetHandler('play', () => setPlaying(true))
    safeSetHandler('pause', () => setPlaying(false))
    safeSetHandler('previoustrack', () => stepPrev())
    safeSetHandler('nexttrack', () => stepNext(false))
    safeSetHandler('seekto', (details) => {
      if (details.seekTime != null && Number.isFinite(details.seekTime)) {
        seekTo(details.seekTime)
      }
    })
  }, [currentTrack, isPlaying, setPlaying, stepNext, stepPrev, seekTo])

  // 7. 同步系统控制中心播放进度条
  useEffect(() => {
    if (
      typeof navigator === 'undefined' ||
      !('mediaSession' in navigator) ||
      typeof navigator.mediaSession.setPositionState !== 'function'
    ) {
      return
    }
    if (
      !currentTrack ||
      !Number.isFinite(durationSeconds) ||
      durationSeconds <= 0
    ) {
      return
    }
    try {
      navigator.mediaSession.setPositionState({
        duration: durationSeconds,
        playbackRate: isPlaying ? 1 : 0,
        position: Math.max(0, Math.min(positionSeconds, durationSeconds)),
      })
    } catch {
      // 某些 WebKit 环境在刚切歌瞬间可能拒绝超界 position
    }
  }, [currentTrack, isPlaying, positionSeconds, durationSeconds])

  return (
    <audio
      ref={audioRef}
      preload="metadata"
      onTimeUpdate={(e) => {
        if (outputTarget !== 'browser') return
        const el = e.currentTarget
        syncClock(el.currentTime, el.duration)
      }}
      onEnded={() => {
        if (outputTarget === 'browser') {
          stepNext(true)
        }
      }}
      className="hidden"
    >
      <track kind="captions" />
    </audio>
  )
}
