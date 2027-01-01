import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef } from 'react'
import {
  buildSongArtworkUrl,
  buildSongStreamUrl,
  createApiClient,
  detectPreferredStreamFormat,
  ensureMediaTicket,
  getApiBaseUrl,
  getApiToken,
  isTauriDesktop,
  prewarmSongStream,
  probeSongStreamSignal,
  type StreamQuality,
  unwrapApiData,
} from '../../api/client'
import {
  type ConnectionMode,
  getDesktopNativePlayerStatus,
  type NativeQueueTrackInput,
  pauseDesktopNative,
  playDesktopNative,
  playDesktopNativeQueue,
  seekDesktopNative,
  setDesktopNativeMute,
  setDesktopNativeRepeat,
  setDesktopNativeVolume,
  stopDesktopNative,
  subscribeDesktopPlaybackState,
  updateDesktopNativeQueue,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import {
  ensureLocalDeviceRegistered,
  reportPlayEvent,
  shouldSyncListeningHeartbeat,
} from '../stats/deviceIdentity'
import { registerAudioElementForSpectrum } from './audioAnalyser'
import {
  type OutputTarget,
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
 * 根据目标音质、续播秒数与服务端 `HEAD` 探测结果，决定是否走服务端 `?offset=` 实时转码 Seek：
 * - `original` 或起始位置接近 0 秒时始终不走服务端偏移；
 * - 服务端返回支持 HTTP Range 的完整文件模式（`original` / `passthrough` / `fallback-original` / `transcoded-cache`）
 *   时返回 `false`，由 `<audio>` 加载元数据后本地 Range 精准定位，既不浪费转码 CPU，也避免直通 MP3 忽略 `offset` 导致重头播；
 * - 仅在未命中缓存的实时流（`transcoded-live` / `transcoded-seek`）或探测缺失时回退服务端偏移起播。
 */
export function shouldUseServerStreamOffset(
  quality: StreamQuality,
  positionSeconds: number,
  probedMode: string | null | undefined,
): boolean {
  if (quality === 'original' || !Number.isFinite(positionSeconds)) {
    return false
  }
  if (positionSeconds <= 0.5) {
    return false
  }
  if (
    probedMode === 'original' ||
    probedMode === 'passthrough' ||
    probedMode === 'fallback-original' ||
    probedMode === 'transcoded-cache'
  ) {
    return false
  }
  return true
}

/**
 * 计算音质切换 / 票据刷新 / 断点恢复时应保留的准确播放位置（秒）：
 * - 若上一次切源的待定位进度（`pendingSeek`）尚未落位，优先保留它，防止快速连切音质时被尚未就绪的 `el.currentTime=0` 冲掉；
 * - 同曲切换且音频已加载时，取 `streamOffset + audioCurrentTime`；
 * - 首次加载或元素尚未加载时，回退 store 中持久化的进度断点。
 */
export function resolveResumePosition(opts: {
  preserveLivePosition: boolean
  pendingSeek: number | null
  streamOffset: number
  audioCurrentTime: number
  audioReadyState: number
  persistedPosition: number
}): number {
  if (opts.preserveLivePosition) {
    if (opts.pendingSeek != null && opts.pendingSeek > 0) {
      return opts.pendingSeek
    }
    const live = opts.streamOffset + opts.audioCurrentTime
    if (live > 0.05 || opts.audioReadyState > 0) {
      return Math.max(0, live)
    }
  }
  return opts.persistedPosition > 0.5 ? opts.persistedPosition : 0
}

/**
 * 等待 `<audio>` 加载完元数据（`readyState >= 1`），以便安全写入 `el.currentTime`。
 */
function waitForAudioMetadata(
  el: HTMLAudioElement,
  isCancelled: () => boolean,
): Promise<boolean> {
  if (el.readyState >= 1) {
    return Promise.resolve(!isCancelled())
  }
  return new Promise((resolve) => {
    let settled = false
    const finish = (ok: boolean) => {
      if (settled) return
      settled = true
      el.removeEventListener('loadedmetadata', onReady)
      el.removeEventListener('canplay', onReady)
      el.removeEventListener('error', onFail)
      el.removeEventListener('abort', onFail)
      window.clearTimeout(timer)
      resolve(ok && !isCancelled())
    }
    const onReady = () => finish(true)
    const onFail = () => finish(false)
    const timer = window.setTimeout(() => finish(el.readyState >= 1), 8000)

    el.addEventListener('loadedmetadata', onReady, { once: true })
    el.addEventListener('canplay', onReady, { once: true })
    el.addEventListener('error', onFail, { once: true })
    el.addEventListener('abort', onFail, { once: true })
  })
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

function resolveAbsoluteUrl(rawUrl: string, normalizedBase: string): string {
  if (/^https?:\/\//i.test(rawUrl)) return rawUrl
  return `${normalizedBase}${rawUrl.startsWith('/') ? '' : '/'}${rawUrl}`
}

/**
 * 构造供桌面端内嵌纯 Rust 引擎消费的完整绝对音频流 URL（确保 `reqwest` 始终拿到带协议与主机的地址）。
 * - 非原音质转码时显式协商 `mp3` 格式以保证 Symphonia 渐进式秒开与任意 Seek；
 * - 远端模式下同步透传 `profile_id`、`audio_hash`、`artwork_url`、`lyrics_url`、`cache_quality` 与 `cache_format`，
 *   打通「缓存命中优先直读 + 未命中边播边存入 Auto LRU」管线。
 */
export function buildNativeQueueTracks(
  tracks: PlayableTrack[],
  streamQuality: StreamQuality,
  remoteContext?: {
    connectionMode: ConnectionMode
    activeProfileId: string | null
  },
): NativeQueueTrackInput[] {
  const token = getApiToken() || null
  const base =
    getApiBaseUrl() ||
    (typeof window !== 'undefined' ? window.location.origin : '')
  const normalizedBase = base.replace(/\/+$/, '')
  const isRemote =
    remoteContext?.connectionMode === 'remote' &&
    Boolean(remoteContext.activeProfileId)
  // 本地模式直读本机盘，始终采用原音质无损直出；远端模式按所选流媒体音质拉流/转码
  const effectiveQuality: StreamQuality = isRemote ? streamQuality : 'original'
  const transcodeFormat = effectiveQuality !== 'original' ? 'mp3' : undefined
  const profileId = isRemote ? (remoteContext?.activeProfileId ?? null) : null

  return tracks.map((track) => {
    const rawUrl = buildSongStreamUrl(track.id, effectiveQuality, {
      format: transcodeFormat,
      version: track.fileMtime ?? undefined,
    })
    const streamUrl = resolveAbsoluteUrl(rawUrl, normalizedBase)
    const artworkUrl = isRemote
      ? resolveAbsoluteUrl(
          buildSongArtworkUrl(track.id, 'full'),
          normalizedBase,
        )
      : null
    const lyricsUrl = isRemote
      ? `${normalizedBase}/api/library/songs/${track.id}/lyrics`
      : null

    return {
      id: track.id,
      title: track.title,
      artist: track.artist,
      album: track.album ?? null,
      duration_seconds: track.durationSeconds ?? null,
      stream_url: streamUrl,
      bearer_token: token,
      ext_hint: transcodeFormat ?? track.sourceFormat ?? null,
      local_path: null,
      profile_id: profileId,
      audio_hash: track.audioHash ?? null,
      artwork_url: artworkUrl,
      lyrics_url: lyricsUrl,
      cache_quality: isRemote ? streamQuality : null,
      cache_format: isRemote ? 'original' : null,
      auto_cache_on_play: isRemote ? null : false,
    }
  })
}

/**
 * 三模式音频播放桥接器（零 DOM 视觉输出）：
 * - `desktop-native` 模式（Tauri 桌面端默认）：通过 Tauri IPC 驱动进程内嵌 `melo-audio-engine` 独立队列播放器，
 *   支持本地与远端 HTTP Progressive 边下边播，且脱离 WebView 存活；
 * - `browser` 模式（Web 浏览器默认 / 桌面端高级兜底）：直接驱动前端 `<audio>` 播放 `/api/library/songs/{id}/stream`；
 * - `remote-daemon` 模式（远端主机扬声器遥控）：通过 v2 HTTP API 遥控服务端纯 Rust 音频引擎并同步播放进度。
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
  const pendingSeekRef = useRef<number | null>(null)
  const lastSeekSeqRef = useRef<number>(0)
  const lastPrewarmedKeyRef = useRef<string | null>(null)
  const prevOutputTargetRef = useRef<OutputTarget | null>(null)
  const nativeLoadedTrackIdRef = useRef<number | null>(null)
  const nativeLoadedQualityRef = useRef<StreamQuality | null>(null)
  const nativeLoadedBaseUrlRef = useRef<string | null>(null)
  const nativeLoadedProfileIdRef = useRef<string | null>(null)
  const nativeQueueSigRef = useRef<string>('')
  const nativeLastPlayingRef = useRef<boolean | null>(null)
  const nativeCommandInFlightRef = useRef<boolean>(false)
  const nativeLastFinishedKeyRef = useRef<string | null>(null)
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
  const connectionMode = useDesktopOfflineStore((s) => s.connectionMode)
  const activeProfileId = useDesktopOfflineStore((s) => s.activeProfileId)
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
  const setNativeAudioStatus = usePlayerStore((s) => s.setNativeAudioStatus)
  const syncFromNativePlayback = usePlayerStore((s) => s.syncFromNativePlayback)
  const setPlaying = usePlayerStore((s) => s.setPlaying)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const scrapePreviewSuppressStats = usePlayerStore(
    (s) => s.scrapePreviewSuppressStats,
  )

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
    if (scrapePreviewSuppressStats) {
      if (existing) syncListeningSession('finalize', false)
      return
    }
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
    scrapePreviewSuppressStats,
    syncListeningSession,
  ])

  // 0.6 播放中周期心跳巡检（15s 首次落库拿回 event_id，之后每 30s 原地更新；同时兜底单曲循环新一轮会话）
  useEffect(() => {
    if (!isPlaying || !currentTrack || scrapePreviewSuppressStats) return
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
    scrapePreviewSuppressStats,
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
      pendingSeekRef.current = null
      return
    }

    if (!currentTrack) {
      el.pause()
      el.removeAttribute('src')
      loadedSongIdRef.current = null
      loadedQualityRef.current = null
      streamOffsetRef.current = 0
      pendingSeekRef.current = null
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
        const position = resolveResumePosition({
          preserveLivePosition: refresh || qualityChanged,
          pendingSeek: pendingSeekRef.current,
          streamOffset: streamOffsetRef.current,
          audioCurrentTime: el.currentTime,
          audioReadyState: el.readyState,
          persistedPosition: persistedPos,
        })
        if (getApiToken()) await ensureMediaTicket(refresh)
        if (cancelled) return

        const preferredFormat =
          streamQuality !== 'original'
            ? detectPreferredStreamFormat()
            : undefined

        let probedMode: string | null = null
        if (position > 0.5 && streamQuality !== 'original') {
          try {
            const probe = await probeSongStreamSignal(
              currentTrack.id,
              streamQuality,
              preferredFormat,
            )
            probedMode = probe?.mode ?? null
          } catch {
            probedMode = null
          }
          if (cancelled) return
        }

        const useServerOffset = shouldUseServerStreamOffset(
          streamQuality,
          position,
          probedMode,
        )
        streamOffsetRef.current = useServerOffset ? position : 0
        pendingSeekRef.current =
          !useServerOffset && position > 0 ? position : null
        loadedSongIdRef.current = currentTrack.id
        loadedQualityRef.current = streamQuality

        el.src = buildSongStreamUrl(currentTrack.id, streamQuality, {
          format: preferredFormat,
          offsetSeconds: useServerOffset ? position : undefined,
          version: currentTrack.fileMtime ?? undefined,
        })
        el.load()

        if (!useServerOffset && position > 0) {
          const ready = await waitForAudioMetadata(el, () => cancelled)
          if (cancelled) return
          if (ready && pendingSeekRef.current != null) {
            const target = pendingSeekRef.current
            const clamped =
              Number.isFinite(el.duration) && el.duration > 0
                ? Math.min(target, Math.max(0, el.duration - 0.1))
                : target
            pendingSeekRef.current = null
            el.currentTime = clamped
            syncClock(
              clamped,
              Number.isFinite(el.duration) && el.duration > 0
                ? el.duration
                : undefined,
            )
          }
        }
      }
      if (cancelled) return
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
  }, [
    outputTarget,
    streamQuality,
    currentTrack,
    isPlaying,
    setPlaying,
    syncClock,
  ])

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

    if (outputTarget === 'desktop-native') {
      void setDesktopNativeVolume(volume).catch(() => {})
      void setDesktopNativeMute(muted).catch(() => {})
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

  // 2.5 桌面原生引擎循环模式同步
  useEffect(() => {
    if (outputTarget !== 'desktop-native' || !isTauriDesktop()) return
    void setDesktopNativeRepeat(repeatMode).catch(() => {})
  }, [outputTarget, repeatMode])

  // 3. 显式 Seek 同步（缓存/原文件走本地 Range，实时流未落盘时走服务端 ?offset= 毫秒起播）
  useEffect(() => {
    if (!seekRequest || seekRequest.seq === lastSeekSeqRef.current) return
    lastSeekSeqRef.current = seekRequest.seq

    if (outputTarget === 'desktop-native') {
      if (!Number.isFinite(seekRequest.seconds)) return
      void seekDesktopNative(Math.max(0, seekRequest.seconds)).catch(() => {})
      return
    }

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
      if (
        pendingSeekRef.current == null &&
        canSeekAudioNatively(el, streamOffsetRef.current, target)
      ) {
        el.currentTime = target
        return
      }
      let cancelled = false
      const runSeek = async () => {
        const preferredFormat =
          streamQuality !== 'original'
            ? detectPreferredStreamFormat()
            : undefined
        let probedMode: string | null = null
        if (target > 0.5 && streamQuality !== 'original') {
          try {
            const probe = await probeSongStreamSignal(
              currentTrack.id,
              streamQuality,
              preferredFormat,
            )
            probedMode = probe?.mode ?? null
          } catch {
            probedMode = null
          }
          if (cancelled) return
        }
        const useServerOffset = shouldUseServerStreamOffset(
          streamQuality,
          target,
          probedMode,
        )
        const nextOffset = useServerOffset ? target : 0
        streamOffsetRef.current = nextOffset
        pendingSeekRef.current = !useServerOffset && target > 0 ? target : null
        el.src = buildSongStreamUrl(currentTrack.id, streamQuality, {
          format: preferredFormat,
          offsetSeconds: nextOffset > 0 ? nextOffset : undefined,
          version: currentTrack.fileMtime ?? undefined,
        })
        el.load()
        if (!useServerOffset && target > 0) {
          const ready = await waitForAudioMetadata(el, () => cancelled)
          if (cancelled) return
          if (ready && pendingSeekRef.current != null) {
            const pendingTarget = pendingSeekRef.current
            const clamped =
              Number.isFinite(el.duration) && el.duration > 0
                ? Math.min(pendingTarget, Math.max(0, el.duration - 0.1))
                : pendingTarget
            pendingSeekRef.current = null
            el.currentTime = clamped
            syncClock(
              clamped,
              Number.isFinite(el.duration) && el.duration > 0
                ? el.duration
                : undefined,
            )
          }
        }
        if (cancelled) return
        if (isPlaying) {
          void el.play().catch(() => {
            setPlaying(false)
          })
        }
      }
      void runSeek()
      return () => {
        cancelled = true
      }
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
    syncClock,
  ])

  // 3.5 桌面端内嵌纯 Rust 引擎事件订阅与状态双向同步（仅 Tauri 桌面端生效）
  useEffect(() => {
    if (!isTauriDesktop()) return
    let disposed = false
    let unlisten: (() => void) | null = null

    void getDesktopNativePlayerStatus().then((snap) => {
      if (!disposed && snap) {
        setNativeAudioStatus(snap.audio_status)
      }
    })

    void subscribeDesktopPlaybackState((evt) => {
      if (disposed) return
      setNativeAudioStatus(evt.audio_status)

      const store = usePlayerStore.getState()
      if (store.outputTarget !== 'desktop-native') return

      if (evt.finished_track_id != null) {
        const finishedKey = `${evt.finished_track_id}:${evt.current_index}:${evt.current_track_id ?? 'none'}`
        if (nativeLastFinishedKeyRef.current !== finishedKey) {
          nativeLastFinishedKeyRef.current = finishedKey
          syncListeningSession('finalize', true)
        }
      }

      const trackChangedByNative =
        evt.current_index >= 0 &&
        evt.current_index < store.tracks.length &&
        evt.current_index !== store.currentIndex &&
        (evt.current_track_id == null ||
          store.tracks[evt.current_index]?.id === evt.current_track_id)

      if (trackChangedByNative) {
        nativeLoadedTrackIdRef.current =
          evt.current_track_id ?? store.tracks[evt.current_index]?.id ?? null
        nativeLastPlayingRef.current = evt.is_playing
        syncFromNativePlayback({
          currentIndex: evt.current_index,
          isPlaying: evt.is_playing,
          positionSeconds: evt.position_seconds ?? undefined,
          durationSeconds: evt.duration_seconds ?? undefined,
          audioStatus: evt.audio_status,
          playingFromCache: evt.playing_from_cache,
        })
        return
      }

      const shouldSyncPlaying =
        !evt.is_loading &&
        !nativeCommandInFlightRef.current &&
        (evt.error != null || evt.is_playing !== store.isPlaying)

      if (shouldSyncPlaying) {
        nativeLastPlayingRef.current = evt.is_playing
      }

      syncFromNativePlayback({
        ...(shouldSyncPlaying ? { isPlaying: evt.is_playing } : {}),
        positionSeconds: evt.position_seconds ?? undefined,
        durationSeconds: evt.duration_seconds ?? undefined,
        audioStatus: evt.audio_status,
        playingFromCache: evt.playing_from_cache,
      })
    }).then((fn) => {
      if (disposed) fn()
      else unlisten = fn
    })

    return () => {
      disposed = true
      unlisten?.()
    }
  }, [setNativeAudioStatus, syncFromNativePlayback, syncListeningSession])

  // 3.6 切离 desktop-native 时停止内嵌引擎并交还媒体键归属权
  useEffect(() => {
    const prev = prevOutputTargetRef.current
    prevOutputTargetRef.current = outputTarget
    if (prev === 'desktop-native' && outputTarget !== 'desktop-native') {
      nativeLoadedTrackIdRef.current = null
      nativeLoadedQualityRef.current = null
      nativeLoadedBaseUrlRef.current = null
      nativeLoadedProfileIdRef.current = null
      nativeQueueSigRef.current = ''
      nativeLastPlayingRef.current = null
      void stopDesktopNative(true).catch(() => {})
    }
  }, [outputTarget])

  // 3.7 desktop-native 模式：将队列、切歌、音质与播停下发给进程内嵌纯 Rust 引擎
  useEffect(() => {
    if (outputTarget !== 'desktop-native' || !isTauriDesktop()) return

    if (!currentTrack) {
      nativeLoadedTrackIdRef.current = null
      nativeLoadedQualityRef.current = null
      nativeLoadedBaseUrlRef.current = null
      nativeLoadedProfileIdRef.current = null
      nativeQueueSigRef.current = ''
      nativeLastPlayingRef.current = false
      void stopDesktopNative(false).catch(() => {})
      return
    }

    let cancelled = false
    const currentBaseUrl = getApiBaseUrl()
    const effectiveProfileId =
      connectionMode === 'remote' ? activeProfileId : null
    const queueSig = tracks.map((t) => t.id).join(',')
    const needsLoad =
      nativeLoadedTrackIdRef.current !== currentTrack.id ||
      nativeLoadedQualityRef.current !== streamQuality ||
      nativeLoadedBaseUrlRef.current !== currentBaseUrl ||
      nativeLoadedProfileIdRef.current !== effectiveProfileId

    if (needsLoad) {
      if (!isPlaying) {
        return
      }
      const resumePos =
        nativeLoadedTrackIdRef.current === currentTrack.id ||
        nativeLoadedTrackIdRef.current === null
          ? usePlayerStore.getState().positionSeconds
          : 0
      const nativeTracks = buildNativeQueueTracks(tracks, streamQuality, {
        connectionMode,
        activeProfileId,
      })
      nativeLoadedTrackIdRef.current = currentTrack.id
      nativeLoadedQualityRef.current = streamQuality
      nativeLoadedBaseUrlRef.current = currentBaseUrl
      nativeLoadedProfileIdRef.current = effectiveProfileId
      nativeQueueSigRef.current = queueSig
      nativeLastPlayingRef.current = true
      nativeLastFinishedKeyRef.current = null
      nativeCommandInFlightRef.current = true

      void playDesktopNativeQueue({
        tracks: nativeTracks,
        startIndex: currentIndex,
        initialPositionSeconds: resumePos > 0.5 ? resumePos : null,
        repeatMode,
        volume,
        muted,
      })
        .then((snap) => {
          if (!cancelled && snap) {
            setNativeAudioStatus(snap.audio_status)
          }
        })
        .catch(() => {
          if (!cancelled) {
            nativeLoadedTrackIdRef.current = null
            setPlaying(false)
          }
        })
        .finally(() => {
          nativeCommandInFlightRef.current = false
        })
      return () => {
        cancelled = true
      }
    }

    if (nativeQueueSigRef.current !== queueSig) {
      nativeQueueSigRef.current = queueSig
      const nativeTracks = buildNativeQueueTracks(tracks, streamQuality, {
        connectionMode,
        activeProfileId,
      })
      void updateDesktopNativeQueue(nativeTracks, currentIndex).catch(() => {})
    }

    if (nativeLastPlayingRef.current !== isPlaying) {
      nativeLastPlayingRef.current = isPlaying
      nativeCommandInFlightRef.current = true
      const req = isPlaying ? playDesktopNative() : pauseDesktopNative()
      void req
        .catch(() => {
          if (!cancelled && isPlaying) setPlaying(false)
        })
        .finally(() => {
          nativeCommandInFlightRef.current = false
        })
    }

    return () => {
      cancelled = true
    }
  }, [
    outputTarget,
    connectionMode,
    activeProfileId,
    currentTrack,
    currentIndex,
    tracks,
    streamQuality,
    isPlaying,
    repeatMode,
    volume,
    muted,
    setNativeAudioStatus,
    setPlaying,
  ])

  // 4. 远端主机扬声器遥控模式（remote-daemon）：将曲目切歌与播停下发给服务端纯 Rust 音频引擎
  useEffect(() => {
    if (outputTarget !== 'remote-daemon' || !currentTrack) return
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

  // 5. 远端主机扬声器遥控模式进度轮询（保证沉浸歌词平滑滚动；加取消守卫、在途防并发锁与异常兜底）
  useEffect(() => {
    if (outputTarget !== 'remote-daemon' || !isPlaying) return
    const api = createApiClient()
    let cancelled = false
    let inFlight = false
    const timer = window.setInterval(() => {
      if (cancelled || inFlight) return
      inFlight = true
      void api
        .GET('/api/player/status')
        .then((resp) => {
          if (cancelled) return
          const snap = resp.data?.data
          if (snap && snap.position_seconds != null) {
            syncClock(
              snap.position_seconds,
              snap.current_song?.duration_seconds ?? undefined,
            )
          }
        })
        .catch(() => {
          // 远端网络闪断或 daemon 重启期间温和忽略单次轮询失败
        })
        .finally(() => {
          inFlight = false
        })
    }, 500)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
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

  // 7. 同步系统控制中心播放进度条（仅在切歌/播放态切换/总时长更新/显式 Seek 时同步，系统会按 playbackRate 自动走表，避免每秒 4 次无意义重渲染与 IPC）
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
    const position =
      seekRequest?.seconds ?? usePlayerStore.getState().positionSeconds
    try {
      navigator.mediaSession.setPositionState({
        duration: durationSeconds,
        playbackRate: isPlaying ? 1 : 0,
        position: Math.max(0, Math.min(position, durationSeconds)),
      })
    } catch {
      // 某些 WebKit 环境在刚切歌瞬间可能拒绝超界 position
    }
  }, [currentTrack, isPlaying, durationSeconds, seekRequest])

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
        // 切音质或断点恢复正在等待 loadedmetadata 定位时，绝不让重置瞬间的 0 秒覆盖进度条
        if (pendingSeekRef.current != null) return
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
