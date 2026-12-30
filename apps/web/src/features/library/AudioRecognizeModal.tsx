import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertCircle,
  AudioWaveform,
  Database,
  FileAudio,
  Headphones,
  Mic,
  Play,
  Radio,
  RefreshCw,
  Square,
  Upload,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useId, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  type RecognizeMatchItem,
  unwrapApiData,
  uploadRecognizeAudio,
} from '../../api/client'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import {
  computeRmsLevel,
  concatFloat32Chunks,
  downsampleMonoPcm,
  encodePcm16WavBytes,
  RECOGNIZE_TARGET_SAMPLE_RATE,
} from './audioWavEncoder'
import {
  BROWSER_LIVE_MAX_SECONDS,
  BROWSER_LIVE_PROBE_SECONDS,
  computeLandmarkCoveragePercent,
  formatRecognizeIndexBytes,
  isHighConfidenceRecognizeMatch,
} from './recognizeUtils'

interface AudioRecognizeModalProps {
  open: boolean
  onClose: () => void
  onNotify: (msg: string) => void
  onOpenIndexPanel?: () => void
}

type RecognizeTab = 'live' | 'upload'
type LiveSourceMode = 'browser_mic' | 'host_capture'

function matchItemToPlayable(item: RecognizeMatchItem) {
  return {
    id: item.song_id,
    title: item.title,
    artist: item.artist || '未知艺人',
    album: item.album ?? null,
    durationSeconds: item.duration_seconds ?? null,
    lyricsSourceKind: item.lyrics_source_kind || 'none',
    isFavorite: item.is_favorite,
    rating: item.rating,
  }
}

/**
 * 纯本地离线听歌识曲居中弹窗：
 * - 零外网、零付费 API，基于本地 SQLite `song_landmarks` 星座图倒排索引匹配曲库原曲；
 * - 支持「实时听歌识曲（浏览器麦克风 / 本机系统声音 Loopback，4s/8s/12s 渐进早停）」与「上传音频片段」；
 * - 命中后展示精确时间偏移，支持「从识别处播放」与「从头播放」。
 *
 * # 参数
 * - `open`：是否展示弹窗
 * - `onClose`：关闭弹窗回调
 * - `onNotify`：通知回调
 * - `onOpenIndexPanel`：可选跳转到曲库维护面板查看索引详情
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function AudioRecognizeModal({
  open,
  onClose,
  onNotify,
  onOpenIndexPanel,
}: AudioRecognizeModalProps) {
  const titleId = useId()
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)

  const [tab, setTab] = useState<RecognizeTab>('live')
  const [liveSource, setLiveSource] = useState<LiveSourceMode>('browser_mic')
  const [selectedDeviceId, setSelectedDeviceId] = useState<string>('')
  const [matches, setMatches] = useState<RecognizeMatchItem[]>([])
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  const [lastElapsedMs, setLastElapsedMs] = useState<number | null>(null)

  // 浏览器麦克风实时录制状态
  const [micListening, setMicListening] = useState(false)
  const [micElapsed, setMicElapsed] = useState(0)
  const [micLevel, setMicLevel] = useState(0)
  const [micProbeCount, setMicProbeCount] = useState(0)

  // 本机 daemon 实时监听轮询开关
  const [hostPolling, setHostPolling] = useState(false)
  const [uploading, setUploading] = useState(false)
  const [dragOver, setDragOver] = useState(false)

  // 浏览器麦克风资源引用
  const mediaStreamRef = useRef<MediaStream | null>(null)
  const audioCtxRef = useRef<AudioContext | null>(null)
  const processorRef = useRef<ScriptProcessorNode | null>(null)
  const pcmChunksRef = useRef<Float32Array[]>([])
  const micSampleRateRef = useRef<number>(44100)
  const micTimerRef = useRef<number | null>(null)
  const micProbeIndexRef = useRef<number>(0)
  const micProbingRef = useRef<boolean>(false)
  const micActiveRef = useRef<boolean>(false)
  const fileInputRef = useRef<HTMLInputElement | null>(null)

  const { data: indexStatus } = useQuery({
    queryKey: ['library-recognize-status'],
    enabled: open,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/recognize/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1500 : false),
  })

  const { data: captureDevices, refetch: refetchDevices } = useQuery({
    queryKey: ['library-recognize-devices'],
    enabled: open && tab === 'live' && liveSource === 'host_capture',
    staleTime: 10_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/recognize/devices')
      return unwrapApiData(resp)
    },
  })

  const { data: hostLiveSnapshot } = useQuery({
    queryKey: ['library-recognize-live-status'],
    enabled: open && hostPolling,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/recognize/live/status')
      return unwrapApiData(resp)
    },
    refetchInterval: hostPolling ? 400 : false,
  })

  const startIndexMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/recognize/index', { body: {} })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ['library-recognize-status'],
      })
      onNotify('已启动后台 Landmark 离线识曲索引构建（仅存本地 SQLite）')
    },
    onError: (err) => {
      onNotify(
        `启动索引构建失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const stopBrowserMic = useCallback(() => {
    micActiveRef.current = false
    setMicListening(false)
    setMicLevel(0)
    if (micTimerRef.current !== null) {
      window.clearInterval(micTimerRef.current)
      micTimerRef.current = null
    }
    if (processorRef.current) {
      processorRef.current.disconnect()
      processorRef.current.onaudioprocess = null
      processorRef.current = null
    }
    if (audioCtxRef.current) {
      void audioCtxRef.current.close()
      audioCtxRef.current = null
    }
    if (mediaStreamRef.current) {
      for (const track of mediaStreamRef.current.getTracks()) {
        track.stop()
      }
      mediaStreamRef.current = null
    }
  }, [])

  const stopHostLive = useCallback(async () => {
    setHostPolling(false)
    try {
      const api = createApiClient()
      await api.POST('/api/library/recognize/live/stop')
    } catch {
      // 忽略已结束会话的停止异常
    }
  }, [])

  // 监听本机 daemon 实时识曲快照变化（自动处理早停命中与结束）
  useEffect(() => {
    if (!hostPolling || !hostLiveSnapshot) return
    if (hostLiveSnapshot.matches.length > 0) {
      setMatches(hostLiveSnapshot.matches)
    }
    if (hostLiveSnapshot.status === 'matched') {
      setHostPolling(false)
      setStatusMessage(
        `已命中曲库歌曲（第 ${hostLiveSnapshot.probe_count} 次试探提前锁定）`,
      )
      setErrorMessage(null)
    } else if (hostLiveSnapshot.status === 'no_match') {
      setHostPolling(false)
      setStatusMessage('未在当前本地曲库中匹配到对应原曲')
      setErrorMessage(null)
    } else if (hostLiveSnapshot.status === 'cancelled') {
      setHostPolling(false)
      setStatusMessage('已停止监听')
    } else if (hostLiveSnapshot.status === 'error') {
      setHostPolling(false)
      setErrorMessage(hostLiveSnapshot.error || '本机采集失败')
    }
  }, [hostPolling, hostLiveSnapshot])

  // 弹窗关闭或卸载时确保释放麦克风与声卡
  useEffect(() => {
    if (!open) {
      stopBrowserMic()
      void stopHostLive()
    }
  }, [open, stopBrowserMic, stopHostLive])

  useEffect(() => {
    return () => {
      stopBrowserMic()
    }
  }, [stopBrowserMic])

  // Esc 快捷键关闭弹窗
  useEffect(() => {
    if (!open) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, onClose])

  const probeBrowserMicBuffer = useCallback(
    async (isFinal: boolean) => {
      if (micProbingRef.current) return
      micProbingRef.current = true
      try {
        const merged = concatFloat32Chunks(pcmChunksRef.current)
        if (merged.length < micSampleRateRef.current) {
          if (isFinal) {
            setStatusMessage('录制的音频过短，请靠近音源重试')
          }
          return
        }
        const downsampled = downsampleMonoPcm(
          merged,
          micSampleRateRef.current,
          RECOGNIZE_TARGET_SAMPLE_RATE,
        )
        const wavBytes = encodePcm16WavBytes(
          downsampled,
          RECOGNIZE_TARGET_SAMPLE_RATE,
        )
        setMicProbeCount((c) => c + 1)
        const res = await uploadRecognizeAudio(wavBytes, 'mic-capture.wav', 5)
        setLastElapsedMs(res.elapsed_ms)
        setMatches(res.matches)
        if (isHighConfidenceRecognizeMatch(res.matches)) {
          stopBrowserMic()
          setStatusMessage(
            `已高置信命中曲库原曲（耗时 ${res.elapsed_ms} ms，已自动早停）`,
          )
          setErrorMessage(null)
          return
        }
        if (isFinal) {
          stopBrowserMic()
          if (res.matches.length > 0) {
            setStatusMessage(`已找到 ${res.matches.length} 首候选曲目`)
          } else {
            setStatusMessage(
              '未在当前本地曲库中匹配到原曲（注：仅支持原曲录音，暂不支持哼唱）',
            )
          }
        }
      } catch (err) {
        if (isFinal) {
          stopBrowserMic()
        }
        setErrorMessage(
          `识曲失败：${err instanceof Error ? err.message : String(err)}`,
        )
      } finally {
        micProbingRef.current = false
      }
    },
    [stopBrowserMic],
  )

  const handleStartBrowserMic = useCallback(async () => {
    setErrorMessage(null)
    setStatusMessage('正在请求浏览器麦克风权限…')
    setMatches([])
    setLastElapsedMs(null)
    setMicProbeCount(0)
    setMicElapsed(0)
    pcmChunksRef.current = []
    micProbeIndexRef.current = 0

    if (!navigator.mediaDevices?.getUserMedia) {
      setErrorMessage(
        '当前浏览器环境不支持麦克风采集（非 HTTPS 远程站点请改用「本机系统声音」或「上传片段」）',
      )
      setStatusMessage(null)
      return
    }

    try {
      // 关闭回声消除与自动降噪，避免浏览器把音乐主旋律当噪声削掉
      const stream = await navigator.mediaDevices.getUserMedia({
        audio: {
          echoCancellation: false,
          noiseSuppression: false,
          autoGainControl: false,
        },
      })
      const ctx = new AudioContext()
      const source = ctx.createMediaStreamSource(stream)
      const processor = ctx.createScriptProcessor(4096, 1, 1)

      mediaStreamRef.current = stream
      audioCtxRef.current = ctx
      processorRef.current = processor
      micSampleRateRef.current = ctx.sampleRate
      micActiveRef.current = true

      processor.onaudioprocess = (event) => {
        if (!micActiveRef.current) return
        const input = event.inputBuffer.getChannelData(0)
        const copy = new Float32Array(input.length)
        copy.set(input)
        pcmChunksRef.current.push(copy)
        setMicLevel(computeRmsLevel(copy))
      }

      source.connect(processor)
      processor.connect(ctx.destination)

      setMicListening(true)
      setStatusMessage('正在聆听… 将在 4s / 8s / 12s 自动试探匹配并早停')
      const startedAt = Date.now()

      micTimerRef.current = window.setInterval(() => {
        if (!micActiveRef.current) return
        const elapsed = (Date.now() - startedAt) / 1000
        setMicElapsed(Math.min(BROWSER_LIVE_MAX_SECONDS, elapsed))

        const nextCheckpoint =
          BROWSER_LIVE_PROBE_SECONDS[micProbeIndexRef.current]
        if (nextCheckpoint !== undefined && elapsed >= nextCheckpoint) {
          micProbeIndexRef.current += 1
          void probeBrowserMicBuffer(false)
        } else if (elapsed >= BROWSER_LIVE_MAX_SECONDS) {
          void probeBrowserMicBuffer(true)
        }
      }, 200)
    } catch (err) {
      stopBrowserMic()
      setErrorMessage(
        `无法打开麦克风：${err instanceof Error ? err.message : String(err)}`,
      )
      setStatusMessage(null)
    }
  }, [probeBrowserMicBuffer, stopBrowserMic])

  const handleStartHostCapture = useCallback(async () => {
    setErrorMessage(null)
    setMatches([])
    setStatusMessage('正在启动本机音频采集监听…')
    try {
      const api = createApiClient()
      const resp = await api.POST('/api/library/recognize/live/start', {
        body: {
          device_id: selectedDeviceId || undefined,
          prefer_loopback: !selectedDeviceId,
          max_seconds: BROWSER_LIVE_MAX_SECONDS,
          top_k: 5,
        },
      })
      unwrapApiData(resp)
      setHostPolling(true)
      setStatusMessage('正在监听本机音频… 将在 4s / 8s / 12s 自动试探并早停')
    } catch (err) {
      setErrorMessage(
        `启动本机采集失败：${err instanceof Error ? err.message : String(err)}`,
      )
      setStatusMessage(null)
    }
  }, [selectedDeviceId])

  const handleRecognizeFile = useCallback(async (file: File) => {
    setErrorMessage(null)
    setMatches([])
    setUploading(true)
    setStatusMessage(`正在离线分析「${file.name}」的星座图特征…`)
    try {
      const res = await uploadRecognizeAudio(file, file.name, 5)
      setLastElapsedMs(res.elapsed_ms)
      setMatches(res.matches)
      if (res.matches.length > 0) {
        setStatusMessage(
          `分析完成（片段 ${res.query_duration_seconds.toFixed(1)}s，耗时 ${res.elapsed_ms} ms），命中 ${res.matches.length} 首候选`,
        )
      } else {
        setStatusMessage(
          `分析完成（耗时 ${res.elapsed_ms} ms），未在当前本地曲库中匹配到对应原曲`,
        )
      }
    } catch (err) {
      setErrorMessage(
        `片段识曲失败：${err instanceof Error ? err.message : String(err)}`,
      )
      setStatusMessage(null)
    } finally {
      setUploading(false)
    }
  }, [])

  const handlePlayMatch = useCallback(
    (item: RecognizeMatchItem, fromOffset: boolean) => {
      const playable = matchItemToPlayable(item)
      const offset = fromOffset ? Math.max(0, item.offset_seconds) : 0
      playFromList([playable], 0, `离线识曲 · ${item.title}`, undefined, offset)
      onNotify(
        fromOffset && offset > 0
          ? `已从 ${formatDuration(offset)} 开始播放「${item.title}」`
          : `开始播放「${item.title}」`,
      )
      onClose()
    },
    [playFromList, onNotify, onClose],
  )

  if (!open) return null

  const coverage = indexStatus?.coverage
  const coveragePct = computeLandmarkCoveragePercent(coverage)
  const indexJob = indexStatus?.job
  const isIndexing = Boolean(indexStatus?.running)
  const isHostListening =
    hostPolling && hostLiveSnapshot?.status === 'listening'
  const activeListening =
    liveSource === 'browser_mic' ? micListening : isHostListening
  const activeLevel =
    liveSource === 'browser_mic'
      ? micLevel
      : (hostLiveSnapshot?.input_level ?? 0)
  const activeElapsed =
    liveSource === 'browser_mic'
      ? micElapsed
      : (hostLiveSnapshot?.elapsed_seconds ?? 0)
  const activeMax =
    liveSource === 'browser_mic'
      ? BROWSER_LIVE_MAX_SECONDS
      : (hostLiveSnapshot?.max_seconds ?? BROWSER_LIVE_MAX_SECONDS)

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-xs"
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) onClose()
      }}
    >
      <div
        className="flex max-h-[86vh] w-full max-w-2xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
        style={{
          background: 'var(--bg-elevated, var(--bg-surface))',
          borderColor: 'var(--border-strong)',
        }}
      >
        {/* 顶栏 */}
        <div
          className="flex items-center justify-between border-b px-5 py-3.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="flex items-center gap-2.5">
            <div
              className="flex h-8 w-8 items-center justify-center rounded-lg"
              style={{
                background: 'var(--accent-soft)',
                color: 'var(--accent-primary)',
              }}
            >
              <AudioWaveform className="h-4.5 w-4.5" />
            </div>
            <div>
              <h2
                id={titleId}
                className="text-sm font-semibold"
                style={{ color: 'var(--text-primary)' }}
              >
                本地曲库离线听歌识曲
              </h2>
              <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                纯 Rust Landmark 星座图匹配 · 零外网依赖 · 仅识别本地曲库原曲
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭听歌识曲弹窗"
            className="rounded-lg p-1.5 transition hover:bg-[var(--bg-hover)]"
            style={{ color: 'var(--text-secondary)' }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* 索引覆盖率状态提示条 */}
        <div
          className="flex flex-wrap items-center justify-between gap-2 border-b px-5 py-2.5 text-xs"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center gap-2">
            <Database
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span style={{ color: 'var(--text-secondary)' }}>
              识曲索引：{coverage?.indexed_songs ?? 0} /{' '}
              {coverage?.total_songs ?? 0} 首（{coveragePct}%）
              {coverage && coverage.index_bytes > 0 && (
                <span className="ml-1.5 opacity-75">
                  · 本地 SQLite{' '}
                  {formatRecognizeIndexBytes(coverage.index_bytes)}
                </span>
              )}
            </span>
          </div>
          <div className="flex items-center gap-2">
            {isIndexing ? (
              <span
                className="inline-flex items-center gap-1 text-[11px]"
                style={{ color: 'var(--accent-primary)' }}
              >
                <RefreshCw className="h-3 w-3 animate-spin" />
                构建中 {indexJob?.processed ?? 0}/{indexJob?.total ?? 0}
              </span>
            ) : (coverage?.missing_songs ?? 0) > 0 ||
              (coverage?.stale_songs ?? 0) > 0 ? (
              <button
                type="button"
                onClick={() => startIndexMutation.mutate()}
                disabled={startIndexMutation.isPending}
                className="rounded-md border px-2.5 py-1 text-[11px] font-medium transition hover:opacity-90"
                style={{
                  background: 'var(--accent-soft)',
                  borderColor: 'var(--accent-primary)',
                  color: 'var(--accent-primary)',
                }}
              >
                一键补算{' '}
                {(coverage?.missing_songs ?? 0) + (coverage?.stale_songs ?? 0)}{' '}
                首索引
              </button>
            ) : null}
            {onOpenIndexPanel && (
              <button
                type="button"
                onClick={() => {
                  onClose()
                  onOpenIndexPanel()
                }}
                className="text-[11px] underline-offset-2 hover:underline"
                style={{ color: 'var(--text-muted)' }}
              >
                索引管理
              </button>
            )}
          </div>
        </div>

        {/* 双 Tab 切换 */}
        <div
          className="flex items-center gap-2 border-b px-5 py-2.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <button
            type="button"
            onClick={() => setTab('live')}
            className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition"
            style={{
              background: tab === 'live' ? 'var(--accent-soft)' : 'transparent',
              color:
                tab === 'live'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            <Radio className="h-3.5 w-3.5" />
            实时听歌识曲
          </button>
          <button
            type="button"
            onClick={() => {
              stopBrowserMic()
              void stopHostLive()
              setTab('upload')
            }}
            className="inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 text-xs font-medium transition"
            style={{
              background:
                tab === 'upload' ? 'var(--accent-soft)' : 'transparent',
              color:
                tab === 'upload'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            <Upload className="h-3.5 w-3.5" />
            上传音频片段
          </button>
        </div>

        {/* 主体内容区 */}
        <div className="flex-1 space-y-4 overflow-y-auto px-5 py-4">
          {coverage && coverage.indexed_songs === 0 && (
            <div
              className="flex items-start gap-2 rounded-xl border p-3 text-xs"
              style={{
                background: 'rgba(245, 158, 11, 0.08)',
                borderColor: 'rgba(245, 158, 11, 0.35)',
                color: 'var(--text-primary)',
              }}
            >
              <AlertCircle className="mt-0.5 h-4 w-4 shrink-0 text-amber-500" />
              <div className="space-y-1">
                <div className="font-medium">尚未建立本地星座图识曲索引</div>
                <p
                  className="text-[11px]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  请先点击上方「一键补算索引」，仅在本地 SQLite
                  建立只读特征索引，绝不改动原始音频文件。
                </p>
              </div>
            </div>
          )}

          {tab === 'live' ? (
            <div className="space-y-3.5">
              {/* 采集源切换：浏览器麦克风 vs 本机系统声音 */}
              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  disabled={activeListening}
                  onClick={() => {
                    setLiveSource('browser_mic')
                    setErrorMessage(null)
                  }}
                  className="flex items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition disabled:opacity-60"
                  style={{
                    background:
                      liveSource === 'browser_mic'
                        ? 'var(--accent-soft)'
                        : 'var(--bg-surface)',
                    borderColor:
                      liveSource === 'browser_mic'
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <Mic
                    className="h-4 w-4 shrink-0"
                    style={{
                      color:
                        liveSource === 'browser_mic'
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                    }}
                  />
                  <div>
                    <div
                      className="text-xs font-medium"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      浏览器麦克风
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      识别外放原曲（Web / 桌面通用）
                    </div>
                  </div>
                </button>

                <button
                  type="button"
                  disabled={activeListening}
                  onClick={() => {
                    setLiveSource('host_capture')
                    setErrorMessage(null)
                  }}
                  className="flex items-center gap-2.5 rounded-xl border px-3 py-2.5 text-left transition disabled:opacity-60"
                  style={{
                    background:
                      liveSource === 'host_capture'
                        ? 'var(--accent-soft)'
                        : 'var(--bg-surface)',
                    borderColor:
                      liveSource === 'host_capture'
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <Headphones
                    className="h-4 w-4 shrink-0"
                    style={{
                      color:
                        liveSource === 'host_capture'
                          ? 'var(--accent-primary)'
                          : 'var(--text-secondary)',
                    }}
                  />
                  <div>
                    <div
                      className="text-xs font-medium"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      本机系统声音 / 环回
                    </div>
                    <div
                      className="text-[10.5px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      调用 daemon cpal 内录或本机声卡
                    </div>
                  </div>
                </button>
              </div>

              {/* 本机采集设备选择器 */}
              {liveSource === 'host_capture' && (
                <div
                  className="space-y-2 rounded-xl border p-3 text-xs"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span
                      className="font-medium"
                      style={{ color: 'var(--text-primary)' }}
                    >
                      选择本机采集源
                    </span>
                    <button
                      type="button"
                      onClick={() => void refetchDevices()}
                      className="inline-flex items-center gap-1 text-[11px] hover:underline"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <RefreshCw className="h-3 w-3" />
                      刷新设备
                    </button>
                  </div>
                  <select
                    value={selectedDeviceId}
                    onChange={(e) => setSelectedDeviceId(e.target.value)}
                    disabled={activeListening}
                    aria-label="选择本机音频采集设备"
                    className="h-8 w-full rounded-lg border px-2.5 text-xs outline-none"
                    style={{
                      background: 'var(--bg-base)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    <option value="">
                      自动优先选择系统环回（Loopback / Monitor）
                    </option>
                    {captureDevices?.devices.map((dev) => (
                      <option key={dev.id} value={dev.id}>
                        {dev.is_loopback ? '[系统环回] ' : '[输入] '}
                        {dev.name}
                      </option>
                    ))}
                  </select>
                  {captureDevices?.loopback_hint && (
                    <p
                      className="text-[11px] leading-relaxed"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {captureDevices.loopback_hint}
                    </p>
                  )}
                </div>
              )}

              {/* 实时监听核心触发区 */}
              <div
                className="flex flex-col items-center gap-3 rounded-xl border px-4 py-5"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <button
                  type="button"
                  onClick={() => {
                    if (activeListening) {
                      if (liveSource === 'browser_mic') stopBrowserMic()
                      else void stopHostLive()
                      setStatusMessage('已手动停止监听')
                    } else if (liveSource === 'browser_mic') {
                      void handleStartBrowserMic()
                    } else {
                      void handleStartHostCapture()
                    }
                  }}
                  className="inline-flex items-center gap-2 rounded-full px-6 py-2.5 text-sm font-medium text-white shadow-md transition hover:opacity-95"
                  style={{
                    background: activeListening
                      ? '#dc2626'
                      : 'var(--accent-primary)',
                  }}
                >
                  {activeListening ? (
                    <>
                      <Square className="h-4 w-4 fill-current" />
                      <span>停止监听 ({activeElapsed.toFixed(1)}s)</span>
                    </>
                  ) : (
                    <>
                      <AudioWaveform className="h-4 w-4" />
                      <span>开始听歌识曲</span>
                    </>
                  )}
                </button>

                {/* 动态音量电平与时间进度 */}
                <div className="w-full max-w-sm space-y-1.5">
                  <div className="flex items-center justify-between text-[11px]">
                    <span style={{ color: 'var(--text-muted)' }}>
                      输入电平 {Math.round(activeLevel * 100)}%
                    </span>
                    <span style={{ color: 'var(--text-muted)' }}>
                      {activeElapsed.toFixed(1)}s / {activeMax}s
                      {liveSource === 'browser_mic' && micProbeCount > 0
                        ? ` · 第 ${micProbeCount} 次试探`
                        : liveSource === 'host_capture' &&
                            (hostLiveSnapshot?.probe_count ?? 0) > 0
                          ? ` · 第 ${hostLiveSnapshot?.probe_count} 次试探`
                          : ''}
                    </span>
                  </div>
                  <div
                    className="h-2 w-full overflow-hidden rounded-full"
                    style={{ background: 'var(--bg-hover)' }}
                  >
                    <div
                      className="h-full rounded-full transition-all duration-150"
                      style={{
                        width: `${Math.max(activeListening ? 6 : 0, Math.round(activeLevel * 100))}%`,
                        background: 'var(--accent-primary)',
                      }}
                    />
                  </div>
                </div>
              </div>
            </div>
          ) : (
            /* Tab 2：上传音频片段 */
            <label
              onDragOver={(e) => {
                e.preventDefault()
                setDragOver(true)
              }}
              onDragLeave={() => setDragOver(false)}
              onDrop={(e) => {
                e.preventDefault()
                setDragOver(false)
                const file = e.dataTransfer.files[0]
                if (file) void handleRecognizeFile(file)
              }}
              className="flex cursor-pointer flex-col items-center justify-center gap-3 rounded-xl border-2 border-dashed px-6 py-8 text-center transition"
              style={{
                background: dragOver
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                borderColor: dragOver
                  ? 'var(--accent-primary)'
                  : 'var(--border-strong)',
              }}
            >
              <FileAudio
                className="h-8 w-8"
                style={{ color: 'var(--accent-primary)' }}
              />
              <div className="space-y-1">
                <p
                  className="text-sm font-medium"
                  style={{ color: 'var(--text-primary)' }}
                >
                  拖放一段 5~15 秒音频片段到这里，或点击选择文件
                </p>
                <p className="text-xs" style={{ color: 'var(--text-muted)' }}>
                  支持 WAV / MP3 / M4A / FLAC / OGG / AAC（上限 25
                  MB），可匹配曲目任意位置并定位播放时间
                </p>
              </div>
              <input
                ref={fileInputRef}
                type="file"
                accept="audio/*,.wav,.mp3,.m4a,.flac,.ogg,.aac"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0]
                  if (file) void handleRecognizeFile(file)
                  e.target.value = ''
                }}
              />
              <span
                className="inline-flex items-center gap-1.5 rounded-lg px-4 py-2 text-xs font-medium text-white transition hover:opacity-95"
                style={{
                  background: 'var(--accent-primary)',
                  opacity: uploading ? 0.6 : 1,
                }}
              >
                {uploading ? (
                  <>
                    <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                    正在分析…
                  </>
                ) : (
                  <>
                    <Upload className="h-3.5 w-3.5" />
                    选择音频片段
                  </>
                )}
              </span>
            </label>
          )}

          {/* 状态与错误信息 */}
          {statusMessage && (
            <div
              className="rounded-lg px-3 py-2 text-xs"
              style={{
                background: 'var(--bg-surface)',
                color: 'var(--text-secondary)',
              }}
            >
              {statusMessage}
              {lastElapsedMs !== null && !activeListening && (
                <span className="ml-1.5 opacity-70">({lastElapsedMs} ms)</span>
              )}
            </div>
          )}
          {errorMessage && (
            <div
              className="flex items-start gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'rgba(239, 68, 68, 0.08)',
                borderColor: 'rgba(239, 68, 68, 0.35)',
                color: '#ef4444',
              }}
            >
              <AlertCircle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <span>{errorMessage}</span>
            </div>
          )}

          {/* 候选命中列表 */}
          {matches.length > 0 && (
            <div className="space-y-2">
              <div
                className="text-xs font-medium"
                style={{ color: 'var(--text-secondary)' }}
              >
                曲库命中结果
              </div>
              <div className="space-y-2">
                {matches.map((item, idx) => (
                  <div
                    key={item.song_id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-xl border p-3"
                    style={{
                      background:
                        idx === 0 ? 'var(--accent-soft)' : 'var(--bg-surface)',
                      borderColor:
                        idx === 0
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                    }}
                  >
                    <div className="flex min-w-0 flex-1 items-center gap-3">
                      <div
                        className="flex h-11 w-11 shrink-0 items-center justify-center overflow-hidden rounded-lg text-xs font-semibold text-white"
                        style={{
                          background: coverFallbackGradient(item.title),
                        }}
                      >
                        <img
                          src={buildSongArtworkUrl(item.song_id, 'thumb')}
                          alt=""
                          onError={(e) => {
                            e.currentTarget.style.display = 'none'
                          }}
                          className="h-full w-full object-cover"
                        />
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-2">
                          <span
                            className="truncate text-sm font-semibold"
                            style={{ color: 'var(--text-primary)' }}
                          >
                            {item.title}
                          </span>
                          <span
                            className="shrink-0 rounded-full px-2 py-0.5 text-[10px] font-semibold"
                            style={{
                              background: 'var(--bg-elevated, var(--bg-base))',
                              color: 'var(--accent-primary)',
                            }}
                          >
                            {Math.round(item.confidence * 100)}% 匹配
                          </span>
                        </div>
                        <div
                          className="mt-0.5 flex flex-wrap items-center gap-1.5 text-xs"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <span className="truncate">
                            {item.artist || '未知艺人'}
                          </span>
                          {item.album && (
                            <>
                              <span className="opacity-40">·</span>
                              <span className="truncate opacity-80">
                                {item.album}
                              </span>
                            </>
                          )}
                          <span className="opacity-40">·</span>
                          <span style={{ color: 'var(--accent-primary)' }}>
                            命中位置 {formatDuration(item.offset_seconds)}
                          </span>
                          <span className="opacity-60">
                            ({item.aligned_votes} 对齐点)
                          </span>
                        </div>
                      </div>
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {item.offset_seconds > 1 && (
                        <button
                          type="button"
                          onClick={() => handlePlayMatch(item, true)}
                          className="inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-medium text-white transition hover:opacity-95"
                          style={{ background: 'var(--accent-primary)' }}
                        >
                          <Play className="h-3 w-3 fill-current" />
                          <span>
                            从 {formatDuration(item.offset_seconds)} 播
                          </span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => handlePlayMatch(item, false)}
                        className="inline-flex items-center gap-1 rounded-lg border px-2.5 py-1.5 text-xs transition hover:bg-[var(--bg-hover)]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-primary)',
                        }}
                      >
                        <Play className="h-3 w-3" />
                        <span>从头播</span>
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
