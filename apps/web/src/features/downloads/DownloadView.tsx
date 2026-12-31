import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  CheckCircle2,
  Download,
  Film,
  FolderOpen,
  Link2,
  Loader2,
  MessageSquareText,
  Music2,
  Play,
  RefreshCw,
  RotateCcw,
  Subtitles,
} from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { formatDuration, getErrorMessage } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import {
  type DownloadProbeResponse,
  fetchDownloaderStatus,
  formatToolSourceLabel,
  listDownloadTasks,
  type MediaDownloadMode,
  type MediaDownloadTaskRecord,
  probeDownloadUrl,
  retryDownloadTask,
  submitDownload,
  updateManagedFfmpeg,
  updateManagedYtdlp,
} from './downloadApi'

interface DownloadViewProps {
  onNotify: (msg: string) => void
}

function formatPhaseLabel(phase?: string | null, status?: string): string {
  switch (phase ?? status) {
    case 'queued':
      return '排队等待中'
    case 'starting':
      return '准备启动'
    case 'downloading_audio':
      return '拉取最高音质原轨'
    case 'remuxing_audio':
      return '无损转封装音轨'
    case 'downloading_mv':
      return '拉取 MV 伴随视频'
    case 'extracting_cover':
      return '处理封面/截帧'
    case 'converting_subtitles':
      return '字幕转 LRC 歌词'
    case 'downloading_danmaku':
      return '保存 B 站弹幕'
    case 'indexing':
      return '增量扫描入库'
    case 'completed':
      return '已入库'
    case 'failed':
      return '下载失败'
    default:
      return phase || status || '处理中'
  }
}

/**
 * 将「key=value」格式的自定义字段文本解析为键值映射（支持逗号、分号或换行分隔）。
 */
function parseCustomFieldsInput(raw: string): Record<string, string> {
  const result: Record<string, string> = {}
  for (const part of raw.split(/[,，;；\n]+/)) {
    const trimmed = part.trim()
    if (!trimmed) continue
    const eqIdx = trimmed.indexOf('=')
    if (eqIdx <= 0) continue
    const key = trimmed.slice(0, eqIdx).trim()
    const val = trimmed.slice(eqIdx + 1).trim()
    if (key && val) {
      result[key] = val
    }
  }
  return result
}

/**
 * 独立「下载收歌」工作台：
 * - 粘贴 YouTube / Bilibili（单曲、分 P、合集）链接预解析；
 * - 支持「纯最高音质原轨（可选指定第 N 秒截帧作封面）」与「原轨 + 保留 MV 视频」双形态；
 * - 支持微调艺人（搬运场景改原唱）、目标曲库子目录、字幕转 LRC、B 站弹幕 sidecar 与防误刮锁定；
 * - 下方实时展示 JobLoom `media_download` 队列进度，支持失败重试与入库后一键试听。
 */
export function DownloadView({ onNotify }: DownloadViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)

  const [urlInput, setUrlInput] = useState('')
  const [probe, setProbe] = useState<DownloadProbeResponse | null>(null)
  const [selectedIndices, setSelectedIndices] = useState<Set<number>>(new Set())
  const [mode, setMode] = useState<MediaDownloadMode>('audio_only')
  const [rootId, setRootId] = useState<number>(0)
  const [subDir, setSubDir] = useState('')
  const [artistOverride, setArtistOverride] = useState('')
  const [albumOverride, setAlbumOverride] = useState('')
  const [customFieldsInput, setCustomFieldsInput] = useState('')
  const [coverFrameSec, setCoverFrameSec] = useState('')
  const [subtitleLang, setSubtitleLang] = useState('')
  const [saveDanmaku, setSaveDanmaku] = useState(true)
  const [lockAutoScrape, setLockAutoScrape] = useState(true)

  const { data: toolStatus } = useQuery({
    queryKey: ['downloader-status'],
    queryFn: fetchDownloaderStatus,
    staleTime: 60_000,
  })

  const { data: rootsResp } = useQuery({
    queryKey: ['library-roots'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/roots')
      return unwrapApiData(resp)
    },
  })

  const writableRoots = useMemo(
    () => (rootsResp?.items ?? []).filter((r) => !r.read_only && r.enabled),
    [rootsResp?.items],
  )

  useEffect(() => {
    const defaultRootId = toolStatus?.default_root_id
    if (defaultRootId && defaultRootId > 0) {
      if (rootId === 0) {
        setRootId(defaultRootId)
      }
      if (!writableRoots.some((r) => r.id === defaultRootId)) {
        void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      }
      return
    }
    if (rootId === 0 && writableRoots.length > 0) {
      setRootId(writableRoots[0].id)
    }
  }, [rootId, toolStatus?.default_root_id, writableRoots, queryClient])

  const updateYtdlpMutation = useMutation({
    mutationFn: () => updateManagedYtdlp(),
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['downloader-status'] })
      void queryClient.invalidateQueries({ queryKey: ['system-tools'] })
      onNotify(`✓ 已安装/更新托管版 yt-dlp ${res.version}（SHA256 校验通过）`)
    },
    onError: (err) => {
      onNotify(`更新 yt-dlp 失败：${getErrorMessage(err)}`)
    },
  })

  const updateFfmpegMutation = useMutation({
    mutationFn: () => updateManagedFfmpeg(),
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['downloader-status'] })
      void queryClient.invalidateQueries({ queryKey: ['system-tools'] })
      void queryClient.invalidateQueries({
        queryKey: ['system-stream-capabilities'],
      })
      onNotify(`✓ 已安装/更新托管版 ${res.version}（SHA256 校验通过）`)
    },
    onError: (err) => {
      onNotify(`安装 ffmpeg 失败：${getErrorMessage(err)}`)
    },
  })

  const { data: tasksResp, refetch: refetchTasks } = useQuery({
    queryKey: ['media-download-tasks'],
    queryFn: () => listDownloadTasks(40),
    refetchInterval: (query) => {
      const items = query.state.data?.items ?? []
      const hasActive = items.some(
        (t) => t.status === 'queued' || t.status === 'running',
      )
      return hasActive ? 2500 : 15_000
    },
  })

  const probeMutation = useMutation({
    mutationFn: (url: string) => probeDownloadUrl(url),
    onSuccess: (res) => {
      setProbe(res)
      setSelectedIndices(new Set(res.entries.map((e) => e.index)))
      setArtistOverride(res.uploader ?? '')
      setAlbumOverride(res.is_playlist ? res.title : '')
      setSaveDanmaku(res.has_danmaku)
      const manualSub = res.subtitles.find((s) => !s.auto_generated)
      setSubtitleLang(manualSub?.lang ?? '')
      onNotify(
        `✓ 解析成功：${res.title}（共 ${res.entries.length} 条，${res.source_platform}）`,
      )
    },
    onError: (err) => {
      onNotify(`链接解析失败：${getErrorMessage(err)}`)
    },
  })

  const submitMutation = useMutation({
    mutationFn: async () => {
      if (!probe) throw new Error('请先解析链接')
      if (!rootId) throw new Error('请先在设置中配置至少一个可写曲库目录')
      const chosen = probe.entries.filter((e) => selectedIndices.has(e.index))
      if (chosen.length === 0) throw new Error('请至少勾选一条待下载条目')

      const parsedFrame =
        coverFrameSec.trim() !== '' ? Number(coverFrameSec.trim()) : null
      if (
        parsedFrame !== null &&
        (!Number.isFinite(parsedFrame) || parsedFrame < 0)
      ) {
        throw new Error('封面截帧秒数必须为非负数字')
      }

      const customFields = parseCustomFieldsInput(customFieldsInput)

      return submitDownload({
        source_platform: probe.source_platform,
        mode,
        root_id: rootId > 0 ? rootId : (toolStatus?.default_root_id ?? null),
        sub_dir: subDir.trim() || null,
        cover_frame_seconds: parsedFrame,
        subtitle_lang: subtitleLang || null,
        save_danmaku: probe.has_danmaku && saveDanmaku,
        lock_auto_scrape: lockAutoScrape,
        custom_fields: customFields,
        entries: chosen.map((e) => ({
          url: e.url,
          source_id: e.source_id ?? null,
          title: e.title,
          artist: artistOverride.trim() || e.uploader || null,
          album: albumOverride.trim() || null,
          uploader: e.uploader ?? probe.uploader ?? null,
          cover_url: e.thumbnail_url ?? probe.thumbnail_url ?? null,
        })),
      })
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['media-download-tasks'] })
      void queryClient.invalidateQueries({ queryKey: ['jobloom-summary'] })
      onNotify(
        res.run_id
          ? `✓ 已提交 JobLoom 批量下载任务（共 ${res.tasks.length} 条），完成后自动入库`
          : `✓ 已加入后台下载队列：${res.tasks[0]?.title ?? ''}`,
      )
      setProbe(null)
      setUrlInput('')
    },
    onError: (err) => {
      onNotify(`提交下载失败：${getErrorMessage(err)}`)
    },
  })

  const retryMutation = useMutation({
    mutationFn: (taskId: string) => retryDownloadTask(taskId),
    onSuccess: (rec) => {
      void queryClient.invalidateQueries({ queryKey: ['media-download-tasks'] })
      onNotify(`✓ 已重新入队下载：${rec.title}`)
    },
    onError: (err) => {
      onNotify(`重试失败：${getErrorMessage(err)}`)
    },
  })

  const handlePlayCompleted = (task: MediaDownloadTaskRecord) => {
    if (!task.song_id) return
    playFromList(
      [
        {
          id: task.song_id,
          title: task.title,
          artist: task.artist ?? task.uploader ?? '未知艺人',
          album: task.album ?? '',
          durationSeconds: null,
        },
      ],
      0,
      '下载收歌',
    )
    onNotify(`▶ 开始播放：${task.title}`)
  }

  const tasks = tasksResp?.items ?? []

  return (
    <section className="melo-view-enter flex flex-1 flex-col overflow-y-auto p-4 md:p-5">
      <div className="mx-auto w-full max-w-[1040px] space-y-4">
        {/* Header & Toolchain Status */}
        <div
          className="rounded-xl border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 font-semibold">
              <Download
                className="h-4 w-4"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>YouTube / Bilibili 音乐与 MV 下载收歌</span>
            </div>
            {toolStatus && (
              <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
                <span
                  title={toolStatus.ytdlp_path || undefined}
                  className="font-mono-num rounded-full border px-2.5 py-0.5"
                  style={{
                    borderColor: toolStatus.ytdlp_available
                      ? 'var(--signal-exclusive)'
                      : 'rgba(239, 68, 68, 0.45)',
                    background: toolStatus.ytdlp_available
                      ? 'var(--signal-exclusive-soft)'
                      : 'rgba(239, 68, 68, 0.1)',
                    color: toolStatus.ytdlp_available
                      ? 'var(--signal-exclusive)'
                      : '#dc2626',
                  }}
                >
                  {toolStatus.ytdlp_available
                    ? `yt-dlp ${toolStatus.ytdlp_version ?? '就绪'} · ${formatToolSourceLabel(toolStatus.ytdlp_source)}`
                    : '未检测到 yt-dlp'}
                </span>
                <button
                  type="button"
                  disabled={updateYtdlpMutation.isPending}
                  onClick={() => updateYtdlpMutation.mutate()}
                  title="拉取官方最新独立版 yt-dlp 并校验 SHA256，落盘至 Melo 托管工具目录"
                  className="melo-pressable inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-50"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  {updateYtdlpMutation.isPending ? (
                    <Loader2 className="h-3 w-3 animate-spin" />
                  ) : (
                    <RefreshCw className="h-3 w-3" />
                  )}
                  <span>
                    {updateYtdlpMutation.isPending
                      ? '拉取中…'
                      : toolStatus.ytdlp_available
                        ? '更新 yt-dlp'
                        : '一键安装 yt-dlp'}
                  </span>
                </button>
                <span
                  title={toolStatus.ffmpeg_path || undefined}
                  className="font-mono-num rounded-full border px-2.5 py-0.5"
                  style={{
                    borderColor: toolStatus.ffmpeg_available
                      ? 'var(--signal-exclusive)'
                      : 'rgba(245, 158, 11, 0.45)',
                    background: toolStatus.ffmpeg_available
                      ? 'var(--signal-exclusive-soft)'
                      : 'rgba(245, 158, 11, 0.1)',
                    color: toolStatus.ffmpeg_available
                      ? 'var(--signal-exclusive)'
                      : '#d97706',
                  }}
                >
                  {toolStatus.ffmpeg_available ? 'ffmpeg 就绪' : '缺少 ffmpeg'}
                </span>
                {!toolStatus.ffmpeg_available && (
                  <button
                    type="button"
                    disabled={updateFfmpegMutation.isPending}
                    onClick={() => updateFfmpegMutation.mutate()}
                    title="拉取托管静态版 ffmpeg 并校验 SHA256，落盘至 Melo 托管工具目录"
                    className="melo-pressable inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-50"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    {updateFfmpegMutation.isPending ? (
                      <Loader2 className="h-3 w-3 animate-spin" />
                    ) : (
                      <Download className="h-3 w-3" />
                    )}
                    <span>
                      {updateFfmpegMutation.isPending
                        ? '安装中…'
                        : '一键安装 ffmpeg'}
                    </span>
                  </button>
                )}
              </div>
            )}
          </div>

          <p
            className="mb-3 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            优先拉取最高音质原轨零二次转码；支持一图流指定秒数截帧作封面、MV
            伴随视频同步播放、B 站字幕自动转 LRC 歌词与 `.danmaku.xml`
            弹幕保存，底层由 JobLoom 队列托管并自动增量入库。
          </p>

          {toolStatus && !toolStatus.ytdlp_available && (
            <div className="mb-3 flex items-start gap-2 rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
              <span>
                宿主机未检测到 <code>yt-dlp</code>，请安装至 <code>PATH</code>{' '}
                后重试。
              </span>
            </div>
          )}

          {/* URL Probe Form */}
          <form
            onSubmit={(e) => {
              e.preventDefault()
              if (urlInput.trim()) {
                probeMutation.mutate(urlInput.trim())
              }
            }}
            className="flex flex-wrap items-center gap-2"
          >
            <div className="relative min-w-[240px] flex-1">
              <Link2
                className="pointer-events-none absolute top-1/2 left-3 h-4 w-4 -translate-y-1/2"
                style={{ color: 'var(--text-muted)' }}
              />
              <input
                type="url"
                value={urlInput}
                onChange={(e) => setUrlInput(e.target.value)}
                placeholder="粘贴 Bilibili BV / 分 P / 合集 或 YouTube 视频 / 播放列表链接…"
                className="h-9 w-full rounded-lg border pr-3 pl-9 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
            <button
              type="submit"
              disabled={
                probeMutation.isPending ||
                !urlInput.trim() ||
                toolStatus?.ytdlp_available === false
              }
              className="melo-pressable inline-flex h-9 items-center gap-1.5 rounded-lg px-4 text-xs font-medium disabled:opacity-45"
              style={{
                background: 'var(--text-primary)',
                color: 'var(--bg-surface)',
              }}
            >
              {probeMutation.isPending ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  <span>解析中…</span>
                </>
              ) : (
                <span>解析链接</span>
              )}
            </button>
          </form>
        </div>

        {/* Probe Preview & Download Configuration Card */}
        {probe && (
          <div
            className="space-y-4 rounded-xl border p-4"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--accent-primary)',
            }}
          >
            <div className="flex flex-wrap items-start gap-3">
              {probe.thumbnail_url ? (
                <img
                  src={probe.thumbnail_url.replace(/^http:\/\//i, 'https://')}
                  alt={probe.title}
                  referrerPolicy="no-referrer"
                  className="h-20 w-32 shrink-0 rounded-lg object-cover"
                />
              ) : (
                <div
                  className="flex h-20 w-32 shrink-0 items-center justify-center rounded-lg"
                  style={{ background: 'var(--bg-elevated)' }}
                >
                  <Music2 className="h-6 w-6 opacity-50" />
                </div>
              )}
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold">{probe.title}</span>
                  <span
                    className="rounded px-1.5 py-0.5 text-[10px] font-medium uppercase"
                    style={{
                      background: 'var(--accent-soft)',
                      color: 'var(--accent-primary)',
                    }}
                  >
                    {probe.source_platform}
                  </span>
                  {probe.has_danmaku && (
                    <span className="rounded bg-pink-500/15 px-1.5 py-0.5 text-[10px] text-pink-600 dark:text-pink-300">
                      支持 B 站弹幕
                    </span>
                  )}
                </div>
                <div
                  className="text-xs"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  UP 主 / 频道：{probe.uploader || '未知'} · 共{' '}
                  {probe.entries.length} 条
                  {probe.duration_seconds
                    ? ` · ${formatDuration(probe.duration_seconds)}`
                    : ''}
                </div>
              </div>
            </div>

            {/* Download Mode Selector */}
            <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
              <button
                type="button"
                onClick={() => setMode('audio_only')}
                className="flex items-start gap-2.5 rounded-lg border p-3 text-left transition"
                style={{
                  background:
                    mode === 'audio_only'
                      ? 'var(--accent-soft)'
                      : 'var(--bg-elevated)',
                  borderColor:
                    mode === 'audio_only'
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                }}
              >
                <Music2
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <div>
                  <div className="text-xs font-semibold">
                    仅最高音质原轨（适合一图流）
                  </div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    无损保留原生音频流，可选截取视频第 N 秒静帧作高清封面
                  </div>
                </div>
              </button>
              <button
                type="button"
                onClick={() => setMode('audio_with_mv')}
                className="flex items-start gap-2.5 rounded-lg border p-3 text-left transition"
                style={{
                  background:
                    mode === 'audio_with_mv'
                      ? 'var(--accent-soft)'
                      : 'var(--bg-elevated)',
                  borderColor:
                    mode === 'audio_with_mv'
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                }}
              >
                <Film
                  className="mt-0.5 h-4 w-4 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <div>
                  <div className="text-xs font-semibold">
                    最高音质原轨 + 保留 MV 视频
                  </div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    音频仍为原生主轨，同目录存 `.mv.mp4`，沉浸页一键切 MV + 弹幕
                  </div>
                </div>
              </button>
            </div>

            {/* Metadata & Target Directory Grid */}
            <div className="grid grid-cols-1 gap-3 text-xs sm:grid-cols-2 lg:grid-cols-3">
              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  目标曲库目录（默认独立隔离目录）
                </span>
                <select
                  value={rootId}
                  onChange={(e) => setRootId(Number(e.target.value))}
                  className="h-8 rounded-md border px-2 text-xs"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                >
                  {writableRoots.length === 0 && (
                    <option value={toolStatus?.default_root_id ?? 0}>
                      {toolStatus?.default_download_dir
                        ? `下载收歌 (${toolStatus.default_download_dir})`
                        : '暂无可写曲库目录'}
                    </option>
                  )}
                  {writableRoots.map((r) => (
                    <option key={r.id} value={r.id}>
                      {r.id === toolStatus?.default_root_id
                        ? `${r.name || '下载收歌'}（默认独立目录）`
                        : r.name || r.path}
                    </option>
                  ))}
                </select>
                {toolStatus?.default_download_dir && (
                  <span
                    className="truncate text-[10.5px]"
                    style={{ color: 'var(--text-muted)' }}
                    title={toolStatus.default_download_dir}
                  >
                    默认隔离目录：{toolStatus.default_download_dir}
                  </span>
                )}
              </label>

              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  子目录（可选，如 OST/Anime）
                </span>
                <div className="relative">
                  <FolderOpen
                    className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2"
                    style={{ color: 'var(--text-muted)' }}
                  />
                  <input
                    value={subDir}
                    onChange={(e) => setSubDir(e.target.value)}
                    placeholder="留空直接放根目录"
                    className="h-8 w-full rounded-md border pr-2 pl-8 text-xs outline-none"
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  />
                </div>
              </label>

              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  艺人（默认 UP 主，搬运可改原唱）
                </span>
                <input
                  value={artistOverride}
                  onChange={(e) => setArtistOverride(e.target.value)}
                  placeholder="留空使用 UP 主名"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </label>

              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  专辑 / 合集名（可选）
                </span>
                <input
                  value={albumOverride}
                  onChange={(e) => setAlbumOverride(e.target.value)}
                  placeholder="可选"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </label>

              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  封面截帧秒数（留空用原缩略图）
                </span>
                <input
                  type="number"
                  min={0}
                  step="0.5"
                  value={coverFrameSec}
                  onChange={(e) => setCoverFrameSec(e.target.value)}
                  placeholder="例如 15（截取第 15 秒静帧）"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </label>

              <label className="flex flex-col gap-1">
                <span style={{ color: 'var(--text-secondary)' }}>
                  自定义字段（可选，key=value）
                </span>
                <input
                  value={customFieldsInput}
                  onChange={(e) => setCustomFieldsInput(e.target.value)}
                  placeholder="例如 series=OST, source=YouTube"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </label>
            </div>

            {/* Subtitles / Danmaku / Auto-scrape Lock Options */}
            <div className="flex flex-wrap items-center gap-4 text-xs">
              {probe.subtitles.length > 0 && (
                <label className="inline-flex items-center gap-1.5">
                  <Subtitles className="h-3.5 w-3.5 text-[var(--accent-primary)]" />
                  <span style={{ color: 'var(--text-secondary)' }}>
                    字幕转 LRC：
                  </span>
                  <select
                    value={subtitleLang}
                    onChange={(e) => setSubtitleLang(e.target.value)}
                    className="h-7 rounded border px-2 text-xs"
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    <option value="">不转换</option>
                    {probe.subtitles.map((sub) => (
                      <option key={sub.lang} value={sub.lang}>
                        {sub.label}
                      </option>
                    ))}
                  </select>
                </label>
              )}

              {probe.has_danmaku && (
                <label className="inline-flex cursor-pointer items-center gap-1.5">
                  <input
                    type="checkbox"
                    checked={saveDanmaku}
                    onChange={(e) => setSaveDanmaku(e.target.checked)}
                  />
                  <MessageSquareText className="h-3.5 w-3.5 text-pink-500" />
                  <span>保存 B 站弹幕（.danmaku.xml）</span>
                </label>
              )}

              <label className="inline-flex cursor-pointer items-center gap-1.5">
                <input
                  type="checkbox"
                  checked={lockAutoScrape}
                  onChange={(e) => setLockAutoScrape(e.target.checked)}
                />
                <span>入库后锁定保护（防自动刮削误改封面/艺人）</span>
              </label>
            </div>

            {/* Multi-P / Playlist Entry Selector */}
            {probe.entries.length > 1 && (
              <div
                className="max-h-52 space-y-1 overflow-y-auto rounded-lg border p-2.5 text-xs"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="mb-1 flex items-center justify-between">
                  <span className="font-medium">
                    勾选待下载分 P / 条目（已选 {selectedIndices.size}/
                    {probe.entries.length}）
                  </span>
                  <div className="flex gap-2">
                    <button
                      type="button"
                      onClick={() =>
                        setSelectedIndices(
                          new Set(probe.entries.map((e) => e.index)),
                        )
                      }
                      className="text-[11px] text-[var(--accent-primary)] hover:underline"
                    >
                      全选
                    </button>
                    <button
                      type="button"
                      onClick={() => setSelectedIndices(new Set())}
                      className="text-[11px] text-[var(--text-muted)] hover:underline"
                    >
                      清空
                    </button>
                  </div>
                </div>
                {probe.entries.map((entry) => {
                  const checked = selectedIndices.has(entry.index)
                  return (
                    <label
                      key={entry.index}
                      className="flex cursor-pointer items-center gap-2 rounded px-1.5 py-1 hover:bg-[var(--bg-hover)]"
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={(e) => {
                          setSelectedIndices((prev) => {
                            const next = new Set(prev)
                            if (e.target.checked) next.add(entry.index)
                            else next.delete(entry.index)
                            return next
                          })
                        }}
                      />
                      <span
                        className="font-mono-num w-6 text-right text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        P{entry.index}
                      </span>
                      <span className="min-w-0 flex-1 truncate">
                        {entry.title}
                      </span>
                      {entry.duration_seconds != null && (
                        <span
                          className="font-mono-num text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {formatDuration(entry.duration_seconds)}
                        </span>
                      )}
                    </label>
                  )
                })}
              </div>
            )}

            <div className="flex items-center justify-end gap-2">
              <button
                type="button"
                onClick={() => setProbe(null)}
                className="rounded-lg border px-3 py-1.5 text-xs hover:bg-[var(--bg-hover)]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                取消
              </button>
              <button
                type="button"
                disabled={
                  submitMutation.isPending ||
                  selectedIndices.size === 0 ||
                  rootId === 0
                }
                onClick={() => submitMutation.mutate()}
                className="melo-pressable inline-flex items-center gap-1.5 rounded-lg px-4 py-1.5 text-xs font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                {submitMutation.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Download className="h-3.5 w-3.5" />
                )}
                <span>加入后台下载（{selectedIndices.size} 条）</span>
              </button>
            </div>
          </div>
        )}

        {/* Download Tasks Queue & History */}
        <div
          className="rounded-xl border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-3 flex items-center justify-between">
            <h3 className="text-sm font-semibold">
              下载队列与入库历史（{tasks.length}）
            </h3>
            <button
              type="button"
              onClick={() => void refetchTasks()}
              className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <RefreshCw className="h-3 w-3" />
              <span>刷新</span>
            </button>
          </div>

          {tasks.length === 0 ? (
            <div
              className="rounded-lg border border-dashed py-8 text-center text-xs"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              还没有下载记录。在上方粘贴 YouTube 或 Bilibili 链接即可开始收歌。
            </div>
          ) : (
            <div className="space-y-2">
              {tasks.map((task) => {
                const isRunning =
                  task.status === 'queued' || task.status === 'running'
                const isDone = task.status === 'completed'
                const isFailed = task.status === 'failed'
                return (
                  <div
                    key={task.id}
                    className="flex flex-wrap items-center justify-between gap-3 rounded-lg border px-3 py-2.5 text-xs"
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        {isRunning && (
                          <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-[var(--accent-primary)]" />
                        )}
                        {isDone && (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-emerald-500" />
                        )}
                        {isFailed && (
                          <AlertTriangle className="h-3.5 w-3.5 shrink-0 text-red-500" />
                        )}
                        <span className="truncate font-medium">
                          {task.title}
                        </span>
                        {task.artist && (
                          <span style={{ color: 'var(--text-secondary)' }}>
                            · {task.artist}
                          </span>
                        )}
                        <span
                          className="rounded px-1.5 py-0.5 text-[10px]"
                          style={{
                            background: 'var(--bg-surface)',
                            color: 'var(--text-muted)',
                          }}
                        >
                          {formatPhaseLabel(task.phase, task.status)}
                        </span>
                        {task.output_mv_path && (
                          <span className="rounded bg-blue-500/15 px-1.5 py-0.5 text-[10px] text-blue-600 dark:text-blue-300">
                            MV
                          </span>
                        )}
                        {task.output_danmaku_path && (
                          <span className="rounded bg-pink-500/15 px-1.5 py-0.5 text-[10px] text-pink-600 dark:text-pink-300">
                            弹幕
                          </span>
                        )}
                        {task.output_lyrics_path && (
                          <span className="rounded bg-emerald-500/15 px-1.5 py-0.5 text-[10px] text-emerald-600 dark:text-emerald-300">
                            LRC
                          </span>
                        )}
                      </div>
                      {isRunning && (
                        <div className="h-1.5 w-full max-w-xs overflow-hidden rounded-full bg-black/10 dark:bg-white/10">
                          <div
                            className="h-full rounded-full transition-all"
                            style={{
                              width: `${Math.max(8, task.progress_percent)}%`,
                              background: 'var(--accent-primary)',
                            }}
                          />
                        </div>
                      )}
                      {isFailed && task.error_message && (
                        <div className="truncate text-[11px] text-red-500">
                          {task.error_message}
                        </div>
                      )}
                    </div>

                    <div className="flex shrink-0 items-center gap-1.5">
                      {isDone && task.song_id && (
                        <button
                          type="button"
                          onClick={() => handlePlayCompleted(task)}
                          className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--bg-hover)]"
                          style={{
                            borderColor: 'var(--accent-primary)',
                            color: 'var(--accent-primary)',
                          }}
                        >
                          <Play className="h-3 w-3" />
                          <span>播放</span>
                        </button>
                      )}
                      {isFailed && (
                        <button
                          type="button"
                          disabled={retryMutation.isPending}
                          onClick={() => retryMutation.mutate(task.id)}
                          className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                          style={{
                            borderColor: 'var(--border-subtle)',
                            color: 'var(--text-primary)',
                          }}
                        >
                          <RotateCcw className="h-3 w-3" />
                          <span>重试</span>
                        </button>
                      )}
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </div>
      </div>
    </section>
  )
}
