import createClient from 'openapi-fetch'
import type { components, paths } from './schema.d.ts'

export type SongSummary = components['schemas']['LibrarySongSummary']
export type SongDetail = components['schemas']['LibrarySongDetail']
export type LibraryStats = components['schemas']['LibraryStatsResponse']
export type AlbumItem = components['schemas']['LibraryAlbumItem']
export type PlaylistSummary = components['schemas']['PlaylistSummaryResponse']
export type PlaylistDetail = components['schemas']['PlaylistDetailResponse']
export type AudioEngineStatus = components['schemas']['AudioEngineStatus']
export type AudioOutputDeviceInfo =
  components['schemas']['AudioOutputDeviceInfo']
export type AudioLevelSnapshot = components['schemas']['AudioLevelSnapshot']
export type PluginSummary = components['schemas']['PluginSummary']
export type PluginTrack = components['schemas']['PluginTrack']
export type UpdateSongTagsRequest =
  components['schemas']['UpdateSongTagsRequest']
export type LyricsResponse = components['schemas']['LibraryLyricsResponse']
export type PlayerSnapshot = components['schemas']['PlayerSnapshot']
export type AuthStatus = components['schemas']['AuthStatusResponse']
export type LibraryRootRecord = components['schemas']['LibraryRootRecord']
export type ScanProgressSnapshot = components['schemas']['ScanProgressSnapshot']
export type LibraryScanStatus =
  components['schemas']['LibraryScanStatusResponse']
export type FsBrowseResponse = components['schemas']['FsBrowseResponse']
export type FsBrowseEntry = components['schemas']['FsBrowseEntry']
export type FolderPlaylistSpec = components['schemas']['FolderPlaylistSpec']
export type LibraryFolderRootSummary =
  components['schemas']['LibraryFolderRootSummary']
export type LibraryFolderItem = components['schemas']['LibraryFolderItem']
export type FolderSongSummary = components['schemas']['FolderSongSummary']
export type LibraryFolderBrowseResponse =
  components['schemas']['LibraryFolderBrowseResponse']
export type PlaylistFileFormat = components['schemas']['PlaylistFileFormat']
export type ExportPathMode = components['schemas']['ExportPathMode']
export type ImportConflictStrategy =
  components['schemas']['ImportConflictStrategy']
export type ImportPreviewEntry = components['schemas']['ImportPreviewEntry']
export type PlaylistImportPreviewResult =
  components['schemas']['PlaylistImportPreviewResult']
export type ServerPlaylistBrowseResponse =
  components['schemas']['ServerPlaylistBrowseResponse']
export type ServerPlaylistFileEntry =
  components['schemas']['ServerPlaylistFileEntry']
export type BatchImportServerDirResponse =
  components['schemas']['BatchImportServerDirResponse']
export type TrackSortBy = components['schemas']['TrackSortBy']
export type SortOrder = components['schemas']['SortOrder']
export type ViewPreferenceRecord = components['schemas']['ViewPreferenceRecord']
export type CustomFontRecord = components['schemas']['CustomFontRecord']
export type CatalogFontItem = components['schemas']['CatalogFontItem']
export type CustomFontListResponse =
  components['schemas']['CustomFontListResponse']
export type UserPreferenceRecord = components['schemas']['UserPreferenceRecord']
export type UserPreferenceResponse =
  components['schemas']['UserPreferenceResponse']
export type LyricsMatchSnippet = components['schemas']['LyricsMatchSnippet']
export type RecognizeAudioResponse =
  components['schemas']['RecognizeAudioResponse']
export type RecognizeMatchItem = components['schemas']['RecognizeMatchItem']
export type RecognizeStatusResponse =
  components['schemas']['RecognizeStatusResponse']
export type CaptureDevicesResponse =
  components['schemas']['CaptureDevicesResponse']
export type LiveRecognizeSnapshot =
  components['schemas']['LiveRecognizeSnapshot']

/** 支持导出/导入的 5 种歌单格式元数据。 */
export const PLAYLIST_EXPORT_FORMATS: {
  format: PlaylistFileFormat
  label: string
  description: string
  supportsPathMode: boolean
}[] = [
  {
    format: 'm3u8',
    label: 'M3U8 通用歌单',
    description: 'UTF-8 编码，跨播放器最通用',
    supportsPathMode: true,
  },
  {
    format: 'json',
    label: 'Melo JSON 无损备份',
    description: '含音频指纹与完整元数据，换机 100% 恢复',
    supportsPathMode: false,
  },
  {
    format: 'pls',
    label: 'PLS 歌单',
    description: '兼容 Winamp / MPD / 电台工具',
    supportsPathMode: true,
  },
  {
    format: 'xspf',
    label: 'XSPF (XML)',
    description: '兼容 VLC / Strawberry / Clementine',
    supportsPathMode: true,
  },
  {
    format: 'csv',
    label: 'CSV 表格',
    description: '兼容 Excel / Exportify / 第三方平台迁移',
    supportsPathMode: false,
  },
]

/**
 * 从响应头 `Content-Disposition` 解析 RFC 5987 UTF-8 文件名，失败时回退默认文件名。
 *
 * # 参数
 * - `headerValue`：`Content-Disposition` 响应头文本
 * - `fallback`：回退文件名
 *
 * # 返回值
 * - `string`：可直接用于下载保存的文件名
 */
export function parseDownloadFilename(
  headerValue: string | null,
  fallback: string,
): string {
  if (!headerValue) return fallback
  const starMatch = headerValue.match(/filename\*\s*=\s*UTF-8''([^;]+)/i)
  if (starMatch?.[1]) {
    try {
      return decodeURIComponent(starMatch[1].trim())
    } catch {
      // 忽略异常编码，退回普通 filename
    }
  }
  const plainMatch = headerValue.match(/filename\s*=\s*"([^"]+)"/i)
  if (plainMatch?.[1]) {
    return plainMatch[1].trim()
  }
  return fallback
}

/**
 * 通过带鉴权的 `fetch` 下载任意歌单为指定格式文件并触发浏览器保存。
 *
 * # 参数
 * - `playlistName`：歌单名
 * - `format`：目标格式（`m3u8` / `json` / `pls` / `xspf` / `csv`）
 * - `pathMode`：路径策略（`relative` 默认或 `absolute`）
 *
 * # 返回值
 * - `Promise<string>`：实际下载的文件名
 */
export async function downloadPlaylistExport(
  playlistName: string,
  format: PlaylistFileFormat,
  pathMode: ExportPathMode = 'relative',
): Promise<string> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams({ format, path_mode: pathMode })
  const url = `${base}/api/playlists/${encodeURIComponent(playlistName)}/export?${params.toString()}`
  const resp = await fetch(url, {
    method: 'GET',
    credentials: token ? 'omit' : 'include',
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) {
    throw new Error(`导出失败 (HTTP ${resp.status})`)
  }
  const blob = await resp.blob()
  const fallback = `${playlistName}.${format}`
  const fileName = parseDownloadFilename(
    resp.headers.get('content-disposition'),
    fallback,
  )
  const objectUrl = URL.createObjectURL(blob)
  const anchor = document.createElement('a')
  anchor.href = objectUrl
  anchor.download = fileName
  document.body.appendChild(anchor)
  anchor.click()
  anchor.remove()
  window.setTimeout(() => URL.revokeObjectURL(objectUrl), 1000)
  return fileName
}

/** 远程音频流音质档位（与后端 `?quality=` 契约对齐）。 */
export type StreamQuality = 'original' | 'high' | 'balanced' | 'saver'

/** 按需流式转码输出编码封装（与后端 `?format=` 契约对齐）。 */
export type StreamFormat = 'opus' | 'mp3' | 'm4a'

export interface StreamQualityOption {
  value: StreamQuality
  label: string
  shortLabel: string
  bitrate: string
  description: string
}

/** 结合当前浏览器实际流式编码计算出来的精确音质文案。 */
export interface ResolvedStreamQualityLabel {
  /** 短档位名（如「均衡」）。 */
  short: string
  /** 当前浏览器实际编码+码率（如 `Opus 160k` / `MP3 192k` / `无损直出`）。 */
  codecBitrate: string
  /** 下拉框与胶囊直接展示的组合文案（如 `均衡 · Opus 160k`）。 */
  compact: string
}

/**
 * 按当前浏览器实际协商的流式编码格式（Opus 或 MP3）格式化各档位的精确码率文案。
 *
 * # 参数
 * - `quality`：音质档位
 * - `format`：可选显式流式编码（缺省自动探测当前浏览器偏好）
 *
 * # 返回值
 * - `ResolvedStreamQualityLabel`：短名、编码码率与组合标签
 */
export function formatStreamQualityLabel(
  quality: StreamQuality,
  format?: StreamFormat,
): ResolvedStreamQualityLabel {
  if (quality === 'original') {
    return {
      short: '原音质',
      codecBitrate: '无损直出',
      compact: '原音质 · 无损直出',
    }
  }
  const activeFormat = format ?? detectPreferredStreamFormat()
  const codecName =
    activeFormat === 'opus' ? 'Opus' : activeFormat === 'mp3' ? 'MP3' : 'AAC'
  const kbpsMap: Record<
    Exclude<StreamQuality, 'original'>,
    { short: string; opus: number; legacy: number }
  > = {
    saver: { short: '省流', opus: 96, legacy: 128 },
    balanced: { short: '均衡', opus: 160, legacy: 192 },
    high: { short: '高音质', opus: 256, legacy: 320 },
  }
  const entry = kbpsMap[quality]
  const kbps = activeFormat === 'opus' ? entry.opus : entry.legacy
  const codecBitrate = `${codecName} ${kbps}k`
  return {
    short: entry.short,
    codecBitrate,
    compact: `${entry.short} · ${codecBitrate}`,
  }
}

/** 四档音质配置元数据（底栏快捷切换器与设置页共用）。 */
export const STREAM_QUALITY_OPTIONS: StreamQualityOption[] = [
  {
    value: 'saver',
    label: '省流模式',
    shortLabel: '省流',
    bitrate: 'Opus 96k / MP3 128k',
    description: '约 2.9 MB/首，弱网移动流量极限省流秒开',
  },
  {
    value: 'balanced',
    label: '均衡模式（Web 默认）',
    shortLabel: '均衡',
    bitrate: 'Opus 160k / MP3 192k',
    description: '约 4.8 MB/首，流式秒开与盲听透明音质兼顾',
  },
  {
    value: 'high',
    label: '高音质模式',
    shortLabel: '高音质',
    bitrate: 'Opus 256k / MP3 320k',
    description: '约 7.6 MB/首，高码率有损流式播放',
  },
  {
    value: 'original',
    label: '原音质直出（桌面默认）',
    shortLabel: '原音质',
    bitrate: '无损原文件',
    description: '零转码直出原始 FLAC / WAV 等母带文件',
  },
]

/** 单曲实际交付信号链路探测结果（来自 `HEAD /api/library/songs/{id}/stream`）。 */
export interface SongStreamSignalProbe {
  mode: string | null
  format: string | null
  quality: string | null
  contentType: string | null
}

/**
 * 轻量探测指定歌曲在当前音质/编码下的真实服务端交付方式（仅发 `HEAD`，不触发转码）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `quality`：目标音质档位
 * - `format`：偏好流式格式
 *
 * # 返回值
 * - `Promise<SongStreamSignalProbe | null>`：真实交付模式与编码摘要
 */
export async function probeSongStreamSignal(
  songId: number,
  quality: StreamQuality,
  format?: StreamFormat,
): Promise<SongStreamSignalProbe | null> {
  const token = getApiToken()
  if (token) await ensureMediaTicket()
  const url = buildSongStreamUrl(songId, quality, {
    format: quality !== 'original' ? format : undefined,
  })
  const resp = await fetch(url, {
    method: 'HEAD',
    cache: 'no-store',
    credentials: token ? 'omit' : 'include',
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) return null
  return {
    mode: resp.headers.get('x-melo-stream-mode'),
    format: resp.headers.get('x-melo-stream-format'),
    quality: resp.headers.get('x-melo-stream-quality'),
    contentType: resp.headers.get('content-type'),
  }
}

/** `/api/system/config` 中 `stream` 段的运行态能力摘要。 */
export interface SystemStreamCapabilities {
  transcode_enabled: boolean
  transcode_available: boolean
  ffmpeg_version: string | null
  transcode_cache_max_bytes: number
  transcode_max_concurrency: number
  supported_qualities: StreamQuality[]
  supported_formats: StreamFormat[]
  default_format: StreamFormat | null
}

let cachedPreferredFormat: StreamFormat | null = null

/**
 * 探测当前浏览器最适合的低延迟流式音频格式：
 * 现代浏览器优先 `Ogg/Opus`（编码快 2–3 倍、体积更小、同码率音质更佳），不支持时自动回退 `MP3`。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `StreamFormat`：`'opus'` 或 `'mp3'`
 */
export function detectPreferredStreamFormat(): StreamFormat {
  if (cachedPreferredFormat) return cachedPreferredFormat
  if (typeof document === 'undefined') return 'opus'
  try {
    const audio = document.createElement('audio')
    if (
      typeof audio.canPlayType === 'function' &&
      audio.canPlayType('audio/ogg; codecs="opus"') !== ''
    ) {
      cachedPreferredFormat = 'opus'
      return cachedPreferredFormat
    }
  } catch {
    // 极端受限环境下退回全平台兼容的 MP3 流
  }
  cachedPreferredFormat = 'mp3'
  return cachedPreferredFormat
}

/** 仅用于单测重置格式探测缓存。 */
export function resetPreferredStreamFormatCache(): void {
  cachedPreferredFormat = null
}

/**
 * 读取服务端 `/api/system/config` 中的流媒体转码能力（是否检测到 ffmpeg、版本与缓存上限）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<SystemStreamCapabilities | null>`：解析后的流能力摘要；旧版服务端无该字段时返回 `null`
 */
export async function fetchSystemStreamCapabilities(): Promise<SystemStreamCapabilities | null> {
  const api = createApiClient()
  const resp = await api.GET('/api/system/config')
  const raw = unwrapApiData(resp) as {
    stream?: Partial<SystemStreamCapabilities>
  } | null
  const stream = raw?.stream
  if (!stream || typeof stream.transcode_available !== 'boolean') {
    return null
  }
  return {
    transcode_enabled: Boolean(stream.transcode_enabled),
    transcode_available: stream.transcode_available,
    ffmpeg_version:
      typeof stream.ffmpeg_version === 'string' ? stream.ffmpeg_version : null,
    transcode_cache_max_bytes: Number(stream.transcode_cache_max_bytes ?? 0),
    transcode_max_concurrency: Number(stream.transcode_max_concurrency ?? 2),
    supported_qualities: Array.isArray(stream.supported_qualities)
      ? (stream.supported_qualities as StreamQuality[])
      : ['original', 'high', 'balanced', 'saver'],
    supported_formats: Array.isArray(stream.supported_formats)
      ? (stream.supported_formats as StreamFormat[])
      : [],
    default_format:
      stream.default_format === 'opus' ||
      stream.default_format === 'mp3' ||
      stream.default_format === 'm4a'
        ? stream.default_format
        : null,
  }
}

const BASE_URL_KEY = 'melo.v2.baseUrl'
const TOKEN_KEY = 'melo.v2.apiToken'
let transientSession: { base: string; token: string } | undefined

// 仅在内存中保存短期只读票据，切换连接或令牌时立即失效。
let media:
  | { base: string; bearer: string; ticket: string; refreshAt: number }
  | undefined

function currentTicket(): string {
  return media &&
    media.base === getApiBaseUrl() &&
    media.bearer === getApiToken() &&
    Date.now() < media.refreshAt
    ? media.ticket
    : ''
}

/** 首次播放、后台休眠唤醒或 Range 读取失败时刷新媒体凭证。 */
export async function ensureMediaTicket(force = false): Promise<void> {
  if (!getApiToken() || (!force && currentTicket())) return
  const result = await createApiClient().GET('/api/auth/status')
  const status = unwrapApiData(result)
  if (status.auth_enabled && (!status.authenticated || !currentTicket())) {
    throw new Error('无法获取媒体票据，请检查远端服务版本和访问令牌')
  }
}

/**
 * 判断当前是否运行在 Tauri v2 桌面容器内。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `boolean`：Tauri 桌面端返回 `true`，浏览器 Web 返回 `false`
 */
export function isTauriDesktop(): boolean {
  return (
    typeof window !== 'undefined' &&
    '__TAURI_INTERNALS__' in (window as unknown as Record<string, unknown>)
  )
}

/**
 * 读取持久化的远端 daemon 基础 URL（留空表示走当前站点同源 `/api`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `string`：规范化后的基础 URL（无尾斜杠）
 */
export function getApiBaseUrl(): string {
  if (typeof window === 'undefined') return ''
  const raw = window.localStorage.getItem(BASE_URL_KEY) ?? ''
  return raw.trim().replace(/\/+$/, '')
}

/**
 * 上传原始音频片段二进制字节至 `/api/library/recognize/audio` 执行纯本地曲库离线识曲。
 *
 * # 参数
 * - `payload`：音频文件 `File`/`Blob` 或 WAV 字节数组
 * - `filename`：文件名（供后端推断音频容器格式）
 * - `topK`：最多返回候选曲目数（默认 5）
 *
 * # 返回值
 * - `Promise<RecognizeAudioResponse>`：识曲命中结果与时间偏移
 */
export async function uploadRecognizeAudio(
  payload: Blob | Uint8Array,
  filename: string,
  topK = 5,
): Promise<RecognizeAudioResponse> {
  const baseUrl = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams({
    filename,
    top_k: String(Math.max(1, Math.min(20, topK))),
  })
  const url = `${baseUrl}/api/library/recognize/audio?${params.toString()}`
  const body =
    payload instanceof Blob
      ? payload
      : new Blob([payload.slice().buffer], { type: 'application/octet-stream' })
  const resp = await fetch(url, {
    method: 'POST',
    credentials: token ? 'omit' : 'include',
    headers: {
      'Content-Type': 'application/octet-stream',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body,
  })
  const json = (await resp.json().catch(() => null)) as {
    code?: number
    msg?: string
    data?: RecognizeAudioResponse | null
  } | null
  if (!resp.ok || !json || json.code !== 0 || !json.data) {
    throw new Error(json?.msg || `识曲请求失败 (HTTP ${resp.status})`)
  }
  return json.data
}

/**
 * 保存远端 daemon 基础 URL。
 *
 * # 参数
 * - `url`：目标基础地址（空字符串表示同源）
 *
 * # 返回值
 * - 无
 */
export function setApiBaseUrl(url: string): void {
  if (typeof window === 'undefined') return
  transientSession = undefined
  media = undefined
  const cleaned = url.trim().replace(/\/+$/, '')
  if (cleaned) {
    window.localStorage.setItem(BASE_URL_KEY, cleaned)
  } else {
    window.localStorage.removeItem(BASE_URL_KEY)
  }
}

/**
 * 读取可选单 Bearer Token（远端访问时生效，本机 loopback 免登可留空）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `string`：Bearer Token 或空字符串
 */
export function getApiToken(): string {
  if (typeof window === 'undefined') return ''
  if (transientSession?.base === getApiBaseUrl()) return transientSession.token
  return (window.localStorage.getItem(TOKEN_KEY) ?? '').trim()
}

/**
 * 保存或清除单 Bearer Token。
 *
 * # 参数
 * - `token`：静态 Bearer Token
 *
 * # 返回值
 * - 无
 */
export function setApiToken(token: string): void {
  if (typeof window === 'undefined') return
  transientSession = undefined
  media = undefined
  const cleaned = token.trim()
  if (cleaned) {
    window.localStorage.setItem(TOKEN_KEY, cleaned)
  } else {
    window.localStorage.removeItem(TOKEN_KEY)
  }
}

/**
 * 解锁远端页面时的临时 Bearer 仅驻留内存；不借登录动作隐式持久化用户凭证。
 */
export function setLoginToken(token: string): void {
  setApiToken('')
  if (token) transientSession = { base: getApiBaseUrl(), token: token.trim() }
}

/**
 * 构造类型安全的 `openapi-fetch` 客户端实例，自动注入 Bearer 鉴权头。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - 绑定 `paths` OpenAPI 契约的强类型客户端
 */
export function createApiClient() {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const client = createClient<paths>({
    baseUrl: base,
    credentials: token ? 'omit' : 'include',
  })
  client.use({
    onRequest({ request, schemaPath }) {
      if (schemaPath === '/api/auth/session') {
        return new Request(request, { credentials: 'include' })
      }
      if (token) {
        request.headers.set('Authorization', `Bearer ${token}`)
      }
      return request
    },
    onResponse({ schemaPath, response }) {
      if (
        schemaPath === '/api/auth/status' &&
        token &&
        base === getApiBaseUrl() &&
        token === getApiToken()
      ) {
        const ticket = response.headers.get('x-melo-media-ticket')
        media =
          response.ok && ticket
            ? {
                base,
                bearer: token,
                ticket,
                refreshAt: Date.now() + 25 * 60_000,
              }
            : undefined
      }
      return response
    },
  })
  return client
}

/**
 * 解包标准 `ApiResponse<T>` 响应载荷，统一抛出可读错误信息。
 *
 * # 参数
 * - `response`：`openapi-fetch` 返回的 `{ data, error }` 结构
 *
 * # 返回值
 * - `T`：业务数据体
 */
export function unwrapApiData<T>(response: {
  data?: { code: number; msg: string; data?: T | null } | undefined
  error?: unknown
}): T {
  if (response.error) {
    const errObj = response.error as { msg?: string; message?: string }
    throw new Error(errObj.msg ?? errObj.message ?? '请求失败')
  }
  if (!response.data) {
    throw new Error('服务未返回有效数据')
  }
  if (response.data.code !== 0) {
    throw new Error(response.data.msg || `API 错误 (${response.data.code})`)
  }
  return response.data.data as T
}

export interface SongStreamUrlOptions {
  /** 偏好流式编码格式（仅在非 `original` 档位下附带）。 */
  format?: StreamFormat
  /** 可选起播时间偏移（秒，> 0 时用于实时流尚未落盘前的快速 Seek）。 */
  offsetSeconds?: number
  /** 可选曲目版本指纹（源音频 `file_mtime` 秒数）；附带后服务端对完整流放宽浏览器原生缓存有效期。 */
  version?: string | number | null
}

/**
 * 构造音频流 URL（供浏览器原生 `<audio>` 拉流播放，支持按需流式转码、编码协商、实时 Seek 偏移、版本指纹与可选短期票据）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `quality`：可选音质档位（`saver` / `balanced` / `high` / `original`）
 * - `options`：可选格式、起播偏移与版本指纹参数
 *
 * # 返回值
 * - `string`：可直接赋值给 `audio.src` 的完整流地址
 */
export function buildSongStreamUrl(
  songId: number,
  quality?: StreamQuality,
  options?: SongStreamUrlOptions,
): string {
  const base = getApiBaseUrl()
  const token = currentTicket()
  const params = new URLSearchParams()
  if (quality) {
    params.set('quality', quality)
  }
  if (options?.format && quality && quality !== 'original') {
    params.set('format', options.format)
  }
  if (
    options?.offsetSeconds != null &&
    Number.isFinite(options.offsetSeconds) &&
    options.offsetSeconds > 0
  ) {
    params.set('offset', options.offsetSeconds.toFixed(2))
  }
  const rawVersion = options?.version
  if (typeof rawVersion === 'number') {
    if (Number.isFinite(rawVersion) && rawVersion > 0) {
      params.set('v', String(Math.trunc(rawVersion)))
    }
  } else if (typeof rawVersion === 'string') {
    const trimmed = rawVersion.trim()
    if (trimmed) {
      params.set('v', trimmed)
    }
  }
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/library/songs/${songId}/stream${qs ? `?${qs}` : ''}`
}

/**
 * 构造歌单自定义封面图片 URL（附带内容 SHA-256 版本参数以自动穿透缓存，并兼容媒体票据鉴权）。
 *
 * # 参数
 * - `playlistName`：歌单名称
 * - `sha256`：封面 Blob SHA-256（可选，用于缓存版本戳）
 *
 * # 返回值
 * - `string`：可直接用于 `<img src>` 的完整地址
 */
export function buildPlaylistCoverUrl(
  playlistName: string,
  sha256?: string | null,
): string {
  const base = getApiBaseUrl()
  const token = currentTicket()
  const params = new URLSearchParams()
  if (sha256) {
    params.set('v', sha256.slice(0, 12))
  }
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/playlists/${encodeURIComponent(playlistName)}/cover${qs ? `?${qs}` : ''}`
}

/**
 * 查询已入库自定义字体列表与精选免费开源字体目录。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<CustomFontListResponse>`：自定义字体列表与目录
 */
export async function listCustomFonts(): Promise<CustomFontListResponse> {
  const api = createApiClient()
  const resp = await api.GET('/api/fonts')
  return unwrapApiData(resp)
}

/**
 * 上传个人歌词字体文件（`.woff2` / `.ttf` / `.otf`，最大 32 MiB，走原始二进制流避免 Base64 膨胀）。
 *
 * # 参数
 * - `file`：待上传字体文件
 * - `name`：可选展示名（默认从文件名推导）
 *
 * # 返回值
 * - `Promise<CustomFontRecord>`：已入库的自定义字体记录
 */
export async function uploadCustomFont(
  file: File,
  name?: string,
): Promise<CustomFontRecord> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams()
  if (name?.trim()) params.set('name', name.trim())
  if (file.name) params.set('filename', file.name)
  const qs = params.toString()
  const url = `${base}/api/fonts${qs ? `?${qs}` : ''}`
  const resp = await fetch(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/octet-stream',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: file,
  })
  const parsed = (await resp.json().catch(() => null)) as {
    data?: CustomFontRecord
    error?: { message?: string }
  } | null
  if (!resp.ok || !parsed?.data) {
    throw new Error(
      parsed?.error?.message ?? `上传字体失败 (HTTP ${resp.status})`,
    )
  }
  return parsed.data
}

/**
 * 从后端拉取已入库自定义字体的原始字节（带 Bearer Token 鉴权，并享受后端不可变强缓存）。
 *
 * # 参数
 * - `fontId`：自定义字体 ID
 *
 * # 返回值
 * - `Promise<ArrayBuffer>`：字体文件原始二进制
 */
export async function fetchCustomFontBinary(
  fontId: number,
): Promise<ArrayBuffer> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const url = `${base}/api/fonts/${fontId}/file`
  const resp = await fetch(url, {
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) {
    throw new Error(`加载自定义字体失败 (HTTP ${resp.status})`)
  }
  return await resp.arrayBuffer()
}

/**
 * 删除指定已入库自定义字体。
 *
 * # 参数
 * - `fontId`：自定义字体 ID
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function deleteCustomFont(fontId: number): Promise<void> {
  const api = createApiClient()
  const resp = await api.DELETE('/api/fonts/{id}', {
    params: { path: { id: fontId } },
  })
  unwrapApiData(resp)
}

/**
 * 触发服务端从内置白名单开源目录拉取精选字体并入库 `BlobStore`。
 *
 * # 参数
 * - `catalogKey`：目录键（如 `lxgw-wenkai` / `noto-serif-sc` / `smiley-sans`）
 *
 * # 返回值
 * - `Promise<CustomFontRecord>`：已入库字体记录
 */
export async function installCatalogFont(
  catalogKey: string,
): Promise<CustomFontRecord> {
  const api = createApiClient()
  const resp = await api.POST('/api/fonts/catalog/{key}/install', {
    params: { path: { key: catalogKey } },
  })
  return unwrapApiData(resp)
}

/**
 * 读取指定命名空间的跨端服务端偏好（未配置时返回 `null`）。
 *
 * # 参数
 * - `namespace`：偏好命名空间（如 `player_skin`）
 *
 * # 返回值
 * - `Promise<Record<string, unknown> | null>`：JSON 对象或 `null`
 */
export async function fetchUserPreference(
  namespace: string,
): Promise<Record<string, unknown> | null> {
  const api = createApiClient()
  const resp = await api.GET('/api/user/preferences/{namespace}', {
    params: { path: { namespace } },
  })
  const data = unwrapApiData(resp)
  if (
    !data.found ||
    !data.preference ||
    typeof data.preference.payload !== 'object' ||
    data.preference.payload === null ||
    Array.isArray(data.preference.payload)
  ) {
    return null
  }
  return data.preference.payload as Record<string, unknown>
}

/**
 * 保存指定命名空间的跨端服务端偏好 JSON。
 *
 * # 参数
 * - `namespace`：偏好命名空间（如 `player_skin`）
 * - `payload`：待持久化对象
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function saveUserPreference(
  namespace: string,
  payload: Record<string, unknown>,
): Promise<void> {
  const api = createApiClient()
  const resp = await api.PUT('/api/user/preferences/{namespace}', {
    params: { path: { namespace } },
    body: { payload },
  })
  unwrapApiData(resp)
}

/**
 * 静默触发服务端低优先级后台预热指定曲目的转码缓存（切下一首时直接命中缓存毫秒起播）。
 *
 * # 参数
 * - `songId`：下一首歌曲 ID
 * - `quality`：目标音质档位
 * - `format`：偏好流式格式
 *
 * # 返回值
 * - `Promise<void>`：完成或温和忽略
 */
export async function prewarmSongStream(
  songId: number,
  quality: StreamQuality,
  format?: StreamFormat,
): Promise<void> {
  if (quality === 'original') return
  const api = createApiClient()
  await api.POST('/api/library/songs/{id}/stream/prewarm', {
    params: {
      path: { id: songId },
      query: {
        quality,
        format,
      },
    },
  })
}

const ARTWORK_REV_STORAGE_KEY = 'melo.v2.artworkRevisions'
const MAX_STORED_ARTWORK_REVISIONS = 64

let artworkRevisionsLoaded = false
let globalArtworkRevision = 0
let latestArtworkRevision = 0
const songArtworkRevisions = new Map<number, number>()

function ensureArtworkRevisionsLoaded(): void {
  if (artworkRevisionsLoaded) return
  artworkRevisionsLoaded = true
  if (typeof window === 'undefined') return
  try {
    const raw = window.sessionStorage.getItem(ARTWORK_REV_STORAGE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as {
      global?: unknown
      songs?: Record<string, unknown>
    }
    if (typeof parsed.global === 'number' && Number.isFinite(parsed.global)) {
      globalArtworkRevision = Math.max(0, Math.trunc(parsed.global))
      latestArtworkRevision = Math.max(
        latestArtworkRevision,
        globalArtworkRevision,
      )
    }
    if (parsed.songs && typeof parsed.songs === 'object') {
      for (const [k, v] of Object.entries(parsed.songs)) {
        const id = Number(k)
        if (
          Number.isInteger(id) &&
          id > 0 &&
          typeof v === 'number' &&
          Number.isFinite(v) &&
          v > 0
        ) {
          const rev = Math.trunc(v)
          songArtworkRevisions.set(id, rev)
          latestArtworkRevision = Math.max(latestArtworkRevision, rev)
        }
      }
    }
  } catch {
    // 忽略 sessionStorage 不可用或损坏数据
  }
}

function persistArtworkRevisions(): void {
  if (typeof window === 'undefined') return
  try {
    const entries = Array.from(songArtworkRevisions.entries()).slice(
      -MAX_STORED_ARTWORK_REVISIONS,
    )
    const songs: Record<string, number> = {}
    for (const [id, rev] of entries) {
      songs[String(id)] = rev
    }
    window.sessionStorage.setItem(
      ARTWORK_REV_STORAGE_KEY,
      JSON.stringify({ global: globalArtworkRevision, songs }),
    )
  } catch {
    // 忽略隐私模式或配额限制
  }
}

/**
 * 递增歌曲封面缓存版本戳，在更换封面或批量回写后立即穿透浏览器 24h 磁盘缓存。
 *
 * # 参数
 * - `songId`：可选歌曲 ID；缺省表示全局刷新（适用于目录级 `cover.jpg` 更新或批量回写）
 *
 * # 返回值
 * - `number`：递增后的最新版本号
 */
export function bumpSongArtworkRevision(songId?: number | null): number {
  ensureArtworkRevisionsLoaded()
  const next = Math.max(latestArtworkRevision + 1, Date.now())
  latestArtworkRevision = next
  if (songId == null || !Number.isInteger(songId) || songId <= 0) {
    globalArtworkRevision = next
    persistArtworkRevisions()
    return globalArtworkRevision
  }
  songArtworkRevisions.delete(songId)
  songArtworkRevisions.set(songId, next)
  if (songArtworkRevisions.size > MAX_STORED_ARTWORK_REVISIONS) {
    const oldestKey = songArtworkRevisions.keys().next().value
    if (oldestKey !== undefined) {
      songArtworkRevisions.delete(oldestKey)
    }
  }
  persistArtworkRevisions()
  return next
}

/** 仅用于单测重置封面版本戳状态。 */
export function resetSongArtworkRevisions(): void {
  artworkRevisionsLoaded = true
  globalArtworkRevision = 0
  latestArtworkRevision = 0
  songArtworkRevisions.clear()
  if (typeof window !== 'undefined') {
    try {
      window.sessionStorage.removeItem(ARTWORK_REV_STORAGE_KEY)
    } catch {
      // ignore
    }
  }
}

/**
 * 构造歌曲封面图片 URL（未换图时保持稳定 URL 命中 24h 浏览器缓存；换图后自动附带 `&v=` 穿透旧缓存）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `size`：`thumb`（列表缩略图）或 `full`（沉浸大图）
 *
 * # 返回值
 * - `string`：封面图片地址
 */
export function buildSongArtworkUrl(
  songId: number,
  size: 'thumb' | 'full' = 'thumb',
): string {
  ensureArtworkRevisionsLoaded()
  const base = getApiBaseUrl()
  const token = currentTicket()
  const params = new URLSearchParams({ size })
  const rev = Math.max(
    globalArtworkRevision,
    songArtworkRevisions.get(songId) ?? 0,
  )
  if (rev > 0) {
    params.set('v', String(rev))
  }
  if (token) {
    params.set('token', token)
  }
  return `${base}/api/library/songs/${songId}/artwork?${params.toString()}`
}

/**
 * 构造 daemon WebSocket 订阅地址（自动将 http/https 转为 ws/wss 并携带可选短期票据）。
 *
 * # 参数
 * - `wsPath`：以 `/api/ws/` 开头的路径
 *
 * # 返回值
 * - `string`：完整 WebSocket URL
 */
export function buildWsUrl(wsPath: string): string {
  const base =
    getApiBaseUrl() ||
    (typeof window !== 'undefined'
      ? window.location.origin
      : 'http://127.0.0.1:38123')
  const wsBase = base.replace(/^http:/i, 'ws:').replace(/^https:/i, 'wss:')
  const token = currentTicket()
  const sep = wsPath.includes('?') ? '&' : '?'
  return token
    ? `${wsBase}${wsPath}${sep}token=${encodeURIComponent(token)}`
    : `${wsBase}${wsPath}`
}
