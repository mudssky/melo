import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef } from 'react'
import {
  buildSongArtworkUrl,
  buildSongStreamUrl,
  createApiClient,
  detectPreferredStreamFormat,
  ensureMediaTicket,
  getApiToken,
  prewarmSongStream,
  unwrapApiData,
} from '../../api/client'
import {
  ensureLocalDeviceRegistered,
  reportPlayEvent,
  shouldSyncListeningHeartbeat,
} from '../stats/deviceIdentity'
import { registerAudioElementForSpectrum } from './audioAnalyser'
import {
  type PlayableTrack,
  type RepeatMode,
  usePlayerStore,
} from './playerStore'

/** 播放稳定 5 秒后才静默预热下一首，避免快速切歌浪费转码 CPU。 */
const PREWARM_DELAY_MS = 5000

/**
 * 判断当前 `<audio>` 元素是否支持本地/HTTP Range 原生瞬时 Seek 到目标秒数。
 *
 * 规则：
 * - 当前处于 `offset > 0` 的偏移流时，浏览器自身时间轴从 0 起算，需要走服务端重定位；
 * - 完整缓存文件或原文件具备有限 `duration` 且 `seekable` 覆盖目标秒数时，直接改 `currentTime` 即可；
 * - 实时流（`duration === Infinity`）若目标仍在已缓冲区间内也允许直接原生回跳，避免多余网络请求。
 *
 * # 参数
 * - `el`：音频元素
 * - `streamOffset`：当前流的服务端起播偏移（秒）
 * - `targetSeconds`：目标秒数
 *
 * # 返回值
 * - `boolean`：`true` 表示可直接设置 `el.currentTime`
 */
export function canSeekAudioNatively(
  el: Pick<HTMLAudioElement, 'duration' | 'seekable'>,
  streamOffset: number,
  targetSeconds: number,
): boolean {
  if (streamOffset > 0) return false
  if (!Number.isFinite(targetSeconds) || targetSeconds < 0) return false
  const seekable = el.seekable
  if (!seekable || seekable.length === 0) return false
  const end = seekable.end(seekable.length - 1)
  if (!Number.isFinite(end)) return false
  if (Number.isFinite(el.duration) && el.duration > 0) {
    return targetSeconds <= end + 0.25
  }
  // 实时 chunked 流未拿到完整时长时，仅允许在已下载缓冲区间内原生回拖
  return targetSeconds <= end
}

/**
 * 计算下一首值得低优先级预热的曲目 ID（仅列表顺序模式下预热，单曲循环/随机跳过）。
 *
 * # 参数
 * - `tracks`：当前播放列表
 * - `currentIndex`：当前曲目索引
 * - `repeatMode`：循环模式
 *
 * # 返回值
 * - `number | null`：下一首歌曲 ID；无需预热时返回 `null`
 */
export function resolveNextPrewarmTrackId(
  tracks: PlayableTrack[],
  currentIndex: number,
  repeatMode: RepeatMode,
): number | null {
  if (repeatMode !== 'list' || tracks.length <= 1 || currentIndex < 0) {
    return null
  }
  const current = tracks[currentIndex]
  const next = tracks[(currentIndex + 1) % tracks.length]
  if (!current || !next || next.id === current.id) {
    return null
  }
  return next.id
}

/**
 * 双通道音频播放桥接器（零 DOM 视觉输出）：
 * - `browser` 模式（Web 浏览器默认）：直接驱动前端 `<audio>` 播放 `/api/library/songs/{id}/stream`
 *   （自动协商 Opus/MP3 实时低延迟流式起播、支持缓存 HTTP Range 拖动与未缓存偏移 Seek、以及下一首静默预热）；
 * - `daemon` 模式（Tauri 桌面端默认 / Web 远程遥控可选）：通过 v2 HTTP API 驱动本机纯 Rust 音频引擎并同步播放进度。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`：隐藏的 `<audio>` 宿主元素
 */
export function AudioPlaybackBridge() {
  const queryClient = useQueryClient()
  const audioRef = useRef<HTMLAudioElement | null>(null)
  const loadedSongIdRef = useRef<number | null>(null)
  const loadedQualityRef = useRef<string | null>(null)
  const streamOffsetRef = useRef<number>(0)
  const lastSeekSeqRef = useRef<number>(0)
  const lastPrewarmedKeyRef = useRef<string | null>(null)
  const telemetryRef = useRef<{
    songId: number
    startedAtIso: string
    accumulatedMs: number
    playingSinceMs: number | null
    trackDurationSeconds: number | null
    contextKind: string
    contextKey: string
    contextLabel: string
    outputTarget: string
    streamQuality: string
    eventId: number | null
    lastSyncedSeconds: number
    inFlightPromise: Promise<number | null> | null
  } | null>(null)

  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const repeatMode = usePlayerStore((s) => s.repeatMode)
  const playlistLabel = usePlayerStore((s) => s.playlistLabel)
  const playlistContext = usePlayerStore((s) => s.playlistContext)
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

  const invalidateStatsQueries = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ['song-stats'] })
    void queryClient.invalidateQueries({ queryKey: ['context-stats'] })
    void queryClient.invalidateQueries({
      queryKey: ['listening-overview'],
    })
    void queryClient.invalidateQueries({ queryKey: ['client-devices'] })
  }, [queryClient])

  const syncListeningSession = useCallback(
    (
      reason: 'tick' | 'pause' | 'finalize',
      naturallyEnded = false,
      keepalive = false,
    ) => {
      const session = telemetryRef.current
      if (!session) return
      const nowMs = Date.now()
      const totalMs =
        session.accumulatedMs +
        (session.playingSinceMs != null
          ? Math.max(0, nowMs - session.playingSinceMs)
          : 0)
      const listenedSeconds = Math.round((totalMs / 1000) * 10) / 10

      const shouldSync = shouldSyncListeningHeartbeat({
        listenedSeconds,
        hasEventId: session.eventId != null,
        lastSyncedSeconds: session.lastSyncedSeconds,
        reason,
        naturallyEnded,
      })

      if (reason === 'finalize') {
        telemetryRef.current = null
        if (!shouldSync) return

        const basePayload = {
          song_id: session.songId,
          context_kind: session.contextKind,
          context_key: session.contextKey,
          context_label: session.contextLabel,
          output_target: session.outputTarget,
          stream_quality: session.streamQuality,
          started_at: session.startedAtIso,
          ended_at: new Date(nowMs).toISOString(),
          listened_seconds: listenedSeconds,
          track_duration_seconds: session.trackDurationSeconds,
          naturally_ended: naturallyEnded,
        }

        if (keepalive) {
          void reportPlayEvent(
            {
              ...basePayload,
              event_id: session.eventId ?? undefined,
            },
            true,
          )
          return
        }

        void (async () => {
          // 若首次心跳建记录仍在飞行中，先等它拿到 event_id 再原地更新最终时长，杜绝重复计次
          let resolvedEventId = session.eventId
          if (resolvedEventId == null && session.inFlightPromise) {
            resolvedEventId = await session.inFlightPromise
          }
          const res = await reportPlayEvent(
            {
              ...basePayload,
              event_id: resolvedEventId ?? undefined,
            },
            false,
          )
          if (res.ok) {
            invalidateStatsQueries()
          }
        })()
        return
      }

      if (!shouldSync || session.inFlightPromise != null) return

      const pending = reportPlayEvent(
        {
          event_id: session.eventId ?? undefined,
          song_id: session.songId,
          context_kind: session.contextKind,
          context_key: session.contextKey,
          context_label: session.contextLabel,
          output_target: session.outputTarget,
          stream_quality: session.streamQuality,
          started_at: session.startedAtIso,
          ended_at: new Date(nowMs).toISOString(),
          listened_seconds: listenedSeconds,
          track_duration_seconds: session.trackDurationSeconds,
          naturally_ended: false,
        },
        false,
      ).then((res) => {
        if (res.ok) {
          if (res.eventId != null) {
            session.eventId = res.eventId
          }
          session.lastSyncedSeconds = Math.max(
            session.lastSyncedSeconds,
            listenedSeconds,
          )
          invalidateStatsQueries()
          return session.eventId
        }
        return session.eventId
      })

      session.inFlightPromise = pending
      void pending.finally(() => {
        if (session.inFlightPromise === pending) {
          session.inFlightPromise = null
        }
      })
    },
    [invalidateStatsQueries],
  )

  // 0. 启动时静默登记当前设备（幂等，保留已有自定义昵称）
  useEffect(() => {
    void ensureLocalDeviceRegistered()
  }, [])

  // 0.5 实时累计当前曲目的真实收听秒数，暂停/切歌/清空时自动原地同步
  useEffect(() => {
    const existing = telemetryRef.current
    if (!currentTrack) {
      if (existing) syncListeningSession('finalize', false)
      return
    }
    if (existing && existing.songId !== currentTrack.id) {
      syncListeningSession('finalize', false)
    }
    if (!telemetryRef.current && isPlaying) {
      telemetryRef.current = {
        songId: currentTrack.id,
        startedAtIso: new Date().toISOString(),
        accumulatedMs: 0,
        playingSinceMs: Date.now(),
        trackDurationSeconds:
          durationSeconds > 0
            ? durationSeconds
            : (currentTrack.durationSeconds ?? null),
        contextKind: playlistContext.kind,
        contextKey: playlistContext.key,
        contextLabel: playlistLabel,
        outputTarget,
        streamQuality,
        eventId: null,
        lastSyncedSeconds: 0,
        inFlightPromise: null,
      }
      return
    }
    const active = telemetryRef.current
    if (!active) return
    if (durationSeconds > 0) {
      active.trackDurationSeconds = durationSeconds
    }
    active.outputTarget = outputTarget
    active.streamQuality = streamQuality
    if (isPlaying) {
      if (active.playingSinceMs == null) {
        active.playingSinceMs = Date.now()
      }
    } else if (active.playingSinceMs != null) {
      active.accumulatedMs += Math.max(0, Date.now() - active.playingSinceMs)
      active.playingSinceMs = null
      syncListeningSession('pause', false)
    }
  }, [
    currentTrack,
    isPlaying,
    durationSeconds,
    playlistContext.kind,
    playlistContext.key,
    playlistLabel,
    outputTarget,
    streamQuality,
    syncListeningSession,
  ])

  // 0.6 播放中周期心跳巡检（15s 首次落库拿回 event_id，之后每 30s 原地更新；同时兜底单曲循环新一轮会话）
  useEffect(() => {
    if (!isPlaying || !currentTrack) return
    const timer = window.setInterval(() => {
      if (!telemetryRef.current) {
        telemetryRef.current = {
          songId: currentTrack.id,
          startedAtIso: new Date().toISOString(),
          accumulatedMs: 0,
          playingSinceMs: Date.now(),
          trackDurationSeconds:
            durationSeconds > 0
              ? durationSeconds
              : (currentTrack.durationSeconds ?? null),
          contextKind: playlistContext.kind,
          contextKey: playlistContext.key,
          contextLabel: playlistLabel,
          outputTarget,
          streamQuality,
          eventId: null,
          lastSyncedSeconds: 0,
          inFlightPromise: null,
        }
        return
      }
      syncListeningSession('tick', false)
    }, 2000)
    return () => window.clearInterval(timer)
  }, [
    isPlaying,
    currentTrack,
    durationSeconds,
    playlistContext.kind,
    playlistContext.key,
    playlistLabel,
    outputTarget,
    streamQuality,
    syncListeningSession,
  ])

  useEffect(() => {
    if (typeof window === 'undefined') return
    const onLeave = () => {
      syncListeningSession('finalize', false, true)
    }
    window.addEventListener('pagehide', onLeave)
    return () => {
      window.removeEventListener('pagehide', onLeave)
    }
  }, [syncListeningSession])

  // 1. 浏览器原生 <audio> 切歌与播停同步
  useEffect(() => {
    const el = audioRef.current
    if (!el) return

    if (outputTarget !== 'browser') {
      el.pause()
      loadedSongIdRef.current = null
      loadedQualityRef.current = null
      streamOffsetRef.current = 0
      return
    }

    if (!currentTrack) {
      el.pause()
      el.removeAttribute('src')
      loadedSongIdRef.current = null
      loadedQualityRef.current = null
      streamOffsetRef.current = 0
      return
    }

    let cancelled = false
    let retried = false
    const syncAudio = async (refresh = false) => {
      const sameTrack = loadedSongIdRef.current === currentTrack.id
      const qualityChanged =
        sameTrack && loadedQualityRef.current !== streamQuality
      // 页面刷新恢复出曲目但尚未点击播放时，暂不主动发流媒体请求，等用户点播放再从断点秒播
      if (!sameTrack && !isPlaying && !refresh) {
        return
      }
      if (refresh || !sameTrack || qualityChanged) {
        // 同一首歌切音质/刷新票据时沿用真实播放进度；首次加载（含刷新恢复后点播放）沿用 store 中的断点进度
        const persistedPos = usePlayerStore.getState().positionSeconds
        const position =
          refresh || qualityChanged
            ? streamOffsetRef.current + el.currentTime
            : persistedPos > 0.5
              ? persistedPos
              : 0
        if (getApiToken()) await ensureMediaTicket(refresh)
        if (cancelled) return

        const preferredFormat =
          streamQuality !== 'original'
            ? detectPreferredStreamFormat()
            : undefined
        const useServerOffset = position > 0.5 && streamQuality !== 'original'
        streamOffsetRef.current = useServerOffset ? position : 0
        el.src = buildSongStreamUrl(currentTrack.id, streamQuality, {
          format: preferredFormat,
          offsetSeconds: useServerOffset ? position : undefined,
        })
        el.load()
        if (!useServerOffset && position > 0) {
          el.currentTime = position
        }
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

  // 1.5 下一首低优先级后台预热：当前曲目稳定播放 5 秒后静默预转下一首，切歌命中缓存毫秒出声
  useEffect(() => {
    if (
      outputTarget !== 'browser' ||
      !isPlaying ||
      streamQuality === 'original' ||
      !currentTrack
    ) {
      return
    }
    const nextTrackId = resolveNextPrewarmTrackId(
      tracks,
      currentIndex,
      repeatMode,
    )
    if (nextTrackId == null) return

    const preferredFormat = detectPreferredStreamFormat()
    const key = `${nextTrackId}:${streamQuality}:${preferredFormat}`
    if (lastPrewarmedKeyRef.current === key) return

    const timer = window.setTimeout(() => {
      lastPrewarmedKeyRef.current = key
      void prewarmSongStream(nextTrackId, streamQuality, preferredFormat).catch(
        () => {
          // 预热属于尽最大努力优化，静默忽略网络或服务端繁忙错误
        },
      )
    }, PREWARM_DELAY_MS)
    return () => window.clearTimeout(timer)
  }, [
    outputTarget,
    isPlaying,
    streamQuality,
    currentTrack,
    tracks,
    currentIndex,
    repeatMode,
  ])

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

  // 3. 显式 Seek 同步（缓存/原文件走本地 Range，实时流未落盘时走服务端 ?offset= 毫秒起播）
  useEffect(() => {
    if (!seekRequest || seekRequest.seq === lastSeekSeqRef.current) return
    lastSeekSeqRef.current = seekRequest.seq

    if (outputTarget === 'browser') {
      const el = audioRef.current
      if (!el || !Number.isFinite(seekRequest.seconds) || !currentTrack) {
        return
      }
      // 刷新恢复后的暂停态尚未加载音频流时，仅记录新断点，等点击播放时一次性按断点拉流
      if (loadedSongIdRef.current !== currentTrack.id && !isPlaying) {
        return
      }
      const target = Math.max(0, seekRequest.seconds)
      if (canSeekAudioNatively(el, streamOffsetRef.current, target)) {
        el.currentTime = target
        return
      }
      const preferredFormat =
        streamQuality !== 'original' ? detectPreferredStreamFormat() : undefined
      // 回到 0 秒时不带 offset，优先直接命中刚落盘完成的磁盘缓存
      const nextOffset =
        target > 0.05 && streamQuality !== 'original' ? target : 0
      streamOffsetRef.current = nextOffset
      el.src = buildSongStreamUrl(currentTrack.id, streamQuality, {
        format: preferredFormat,
        offsetSeconds: nextOffset > 0 ? nextOffset : undefined,
      })
      el.load()
      if (nextOffset === 0 && target > 0) {
        el.currentTime = target
      }
      if (isPlaying) {
        void el.play().catch(() => {
          setPlaying(false)
        })
      }
      return
    }

    const api = createApiClient()
    void api.POST('/api/player/seek', {
      body: { target: String(Math.max(0, Math.floor(seekRequest.seconds))) },
    })
  }, [
    outputTarget,
    seekRequest,
    currentTrack,
    streamQuality,
    isPlaying,
    setPlaying,
  ])

  // 4. Daemon 遥控模式：将曲目切歌与播停下发给纯 Rust 音频引擎
  useEffect(() => {
    if (outputTarget !== 'daemon' || !currentTrack) return
    const api = createApiClient()
    let cancelled = false

    const syncDaemonTrack = async () => {
      if (loadedSongIdRef.current !== currentTrack.id) {
        if (!isPlaying) return
        loadedSongIdRef.current = currentTrack.id
        const resumePosition = usePlayerStore.getState().positionSeconds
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
            if (resumePosition > 0.5) {
              await api.POST('/api/player/seek', {
                body: { target: String(Math.floor(resumePosition)) },
              })
            }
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

  // 注册全局 <audio> 宿主与流偏移给频谱分析器及 60fps 逐字歌词时钟（惰性绑定，零额外开销）
  useEffect(() => {
    registerAudioElementForSpectrum(
      audioRef.current,
      () => streamOffsetRef.current,
    )
    return () => registerAudioElementForSpectrum(null, null)
  }, [])

  return (
    <audio
      ref={audioRef}
      crossOrigin="use-credentials"
      preload="auto"
      onTimeUpdate={(e) => {
        if (outputTarget !== 'browser') return
        const el = e.currentTarget
        const actualPosition = streamOffsetRef.current + el.currentTime
        const reportedDuration =
          streamOffsetRef.current === 0 && Number.isFinite(el.duration)
            ? el.duration
            : undefined
        syncClock(actualPosition, reportedDuration)
      }}
      onEnded={() => {
        if (outputTarget === 'browser') {
          syncListeningSession('finalize', true)
          stepNext(true)
        }
      }}
      className="hidden"
    >
      <track kind="captions" />
    </audio>
  )
}
