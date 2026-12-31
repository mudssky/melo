import { getApiBaseUrl, getApiToken } from '../../api/client'

export type MediaDownloadMode = 'audio_only' | 'audio_with_mv'

export type ToolSource = 'configured' | 'managed' | 'system_path' | 'missing'

export interface ExternalToolStatus {
  name: string
  available: boolean
  source: ToolSource
  path?: string | null
  version?: string | null
  managed_path?: string | null
  managed_installed: boolean
  can_manage_update: boolean
  install_hint?: string | null
}

export interface SystemToolsResponse {
  ffmpeg: ExternalToolStatus
  ytdlp: ExternalToolStatus
}

export interface UpdateYtdlpResponse {
  version: string
  path: string
  source: ToolSource
  sha256: string
}

export interface UpdateFfmpegResponse {
  version: string
  path: string
  source: ToolSource
  sha256: string
}

export interface DownloaderStatusResponse {
  ytdlp_available: boolean
  ytdlp_version?: string | null
  ytdlp_source: ToolSource
  ytdlp_path?: string | null
  ytdlp_managed_installed: boolean
  ffmpeg_available: boolean
  ffmpeg_version?: string | null
  ffmpeg_source: ToolSource
  ffmpeg_path?: string | null
  default_download_dir: string
  default_root_id?: number | null
}

export interface DownloadSubtitleTrack {
  lang: string
  label: string
  auto_generated: boolean
}

export interface DownloadProbeEntry {
  index: number
  url: string
  source_id?: string | null
  title: string
  uploader?: string | null
  duration_seconds?: number | null
  thumbnail_url?: string | null
}

export interface DownloadProbeResponse {
  source_platform: string
  url: string
  title: string
  uploader?: string | null
  thumbnail_url?: string | null
  duration_seconds?: number | null
  source_id?: string | null
  is_playlist: boolean
  has_danmaku: boolean
  subtitles: DownloadSubtitleTrack[]
  entries: DownloadProbeEntry[]
}

export interface SubmitDownloadEntryInput {
  url: string
  source_id?: string | null
  title: string
  artist?: string | null
  album?: string | null
  uploader?: string | null
  cover_url?: string | null
}

export interface SubmitDownloadRequest {
  source_platform: string
  mode: MediaDownloadMode
  root_id?: number | null
  sub_dir?: string | null
  cover_frame_seconds?: number | null
  subtitle_lang?: string | null
  save_danmaku: boolean
  lock_auto_scrape: boolean
  custom_fields: Record<string, string>
  entries: SubmitDownloadEntryInput[]
}

export interface MediaDownloadTaskRecord {
  id: string
  jobloom_job_id?: string | null
  jobloom_run_id?: string | null
  url: string
  source_platform: string
  source_id?: string | null
  mode: MediaDownloadMode
  title: string
  artist?: string | null
  album?: string | null
  uploader?: string | null
  cover_url?: string | null
  target_dir: string
  status: string
  phase?: string | null
  progress_percent: number
  output_audio_path?: string | null
  output_mv_path?: string | null
  output_danmaku_path?: string | null
  output_lyrics_path?: string | null
  song_id?: number | null
  error_message?: string | null
  created_at: string
  updated_at: string
}

export interface SubmitDownloadResponse {
  run_id?: string | null
  tasks: MediaDownloadTaskRecord[]
}

export interface MediaDownloadTaskListResponse {
  items: MediaDownloadTaskRecord[]
}

export interface DanmakuItem {
  time: number
  mode: number
  size: number
  color: string
  text: string
}

export interface SongDanmakuResponse {
  song_id: number
  has_danmaku: boolean
  has_mv: boolean
  total: number
  items: DanmakuItem[]
}

async function requestJson<T>(
  path: string,
  init?: { method?: 'GET' | 'POST' | 'DELETE'; body?: unknown },
): Promise<T> {
  const base = getApiBaseUrl().trim().replace(/\/+$/, '')
  const token = getApiToken().trim()
  const headers: Record<string, string> = { Accept: 'application/json' }
  if (init?.body !== undefined) {
    headers['Content-Type'] = 'application/json'
  }
  if (token) {
    headers.Authorization = `Bearer ${token}`
  }
  const resp = await fetch(`${base}${path}`, {
    method: init?.method ?? 'GET',
    credentials: token ? 'omit' : 'include',
    headers,
    body: init?.body !== undefined ? JSON.stringify(init.body) : undefined,
  })
  const envelope = (await resp.json().catch(() => null)) as {
    code?: number
    msg?: string
    data?: T
  } | null
  if (
    !resp.ok ||
    !envelope ||
    envelope.code !== 0 ||
    envelope.data === undefined
  ) {
    throw new Error(envelope?.msg || `HTTP ${resp.status}`)
  }
  return envelope.data
}

export function fetchDownloaderStatus(): Promise<DownloaderStatusResponse> {
  return requestJson<DownloaderStatusResponse>('/api/downloads/status')
}

export function fetchSystemTools(): Promise<SystemToolsResponse> {
  return requestJson<SystemToolsResponse>('/api/system/tools')
}

export function updateManagedYtdlp(): Promise<UpdateYtdlpResponse> {
  return requestJson<UpdateYtdlpResponse>('/api/system/tools/yt-dlp/update', {
    method: 'POST',
  })
}

export function removeManagedYtdlp(): Promise<SystemToolsResponse> {
  return requestJson<SystemToolsResponse>('/api/system/tools/yt-dlp/managed', {
    method: 'DELETE',
  })
}

export function updateManagedFfmpeg(): Promise<UpdateFfmpegResponse> {
  return requestJson<UpdateFfmpegResponse>('/api/system/tools/ffmpeg/update', {
    method: 'POST',
  })
}

export function removeManagedFfmpeg(): Promise<SystemToolsResponse> {
  return requestJson<SystemToolsResponse>('/api/system/tools/ffmpeg/managed', {
    method: 'DELETE',
  })
}

export function formatToolSourceLabel(source: ToolSource): string {
  switch (source) {
    case 'managed':
      return '托管版'
    case 'configured':
      return '自定义路径'
    case 'system_path':
      return '系统 PATH'
    default:
      return '未安装'
  }
}

export function probeDownloadUrl(url: string): Promise<DownloadProbeResponse> {
  return requestJson<DownloadProbeResponse>('/api/downloads/probe', {
    method: 'POST',
    body: { url },
  })
}

export function submitDownload(
  req: SubmitDownloadRequest,
): Promise<SubmitDownloadResponse> {
  return requestJson<SubmitDownloadResponse>('/api/downloads/submit', {
    method: 'POST',
    body: req,
  })
}

export function listDownloadTasks(
  limit = 50,
): Promise<MediaDownloadTaskListResponse> {
  return requestJson<MediaDownloadTaskListResponse>(
    `/api/downloads/tasks?limit=${limit}`,
  )
}

export function retryDownloadTask(
  taskId: string,
): Promise<MediaDownloadTaskRecord> {
  return requestJson<MediaDownloadTaskRecord>(
    `/api/downloads/tasks/${encodeURIComponent(taskId)}/retry`,
    { method: 'POST' },
  )
}

export function fetchSongDanmaku(songId: number): Promise<SongDanmakuResponse> {
  return requestJson<SongDanmakuResponse>(
    `/api/library/songs/${songId}/danmaku`,
  )
}
