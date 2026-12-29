import { useEffect, useRef } from 'react'
import {
  buildSongStreamUrl,
  createApiClient,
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
  const lastSeekSeqRef = useRef<number>(0)

  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const volume = usePlayerStore((s) => s.volume)
  const muted = usePlayerStore((s) => s.muted)
  const seekRequest = usePlayerStore((s) => s.seekRequest)
  const syncClock = usePlayerStore((s) => s.syncClock)
  const setPlaying = usePlayerStore((s) => s.setPlaying)
  const stepNext = usePlayerStore((s) => s.stepNext)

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
      return
    }

    if (!currentTrack) {
      el.pause()
      el.removeAttribute('src')
      loadedSongIdRef.current = null
      return
    }

    if (loadedSongIdRef.current !== currentTrack.id) {
      el.src = buildSongStreamUrl(currentTrack.id)
      el.load()
      loadedSongIdRef.current = currentTrack.id
    }

    if (isPlaying) {
      void el.play().catch(() => {
        setPlaying(false)
      })
    } else {
      el.pause()
    }
  }, [outputTarget, currentTrack, isPlaying, setPlaying])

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
