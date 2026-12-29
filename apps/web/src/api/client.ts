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

/** 远程音频流音质档位（与后端 `?quality=` 契约对齐）。 */
export type StreamQuality = 'original' | 'high' | 'balanced' | 'saver'

export interface StreamQualityOption {
  value: StreamQuality
  label: string
  shortLabel: string
  bitrate: string
  description: string
}

/** 四档音质配置元数据（底栏快捷切换器与设置页共用）。 */
export const STREAM_QUALITY_OPTIONS: StreamQualityOption[] = [
  {
    value: 'saver',
    label: '省流模式',
    shortLabel: '省流 128k',
    bitrate: '128 kbps AAC',
    description: '约 3.5 MB/首，弱网移动流量极限省流',
  },
  {
    value: 'balanced',
    label: '均衡模式（Web 默认）',
    shortLabel: '均衡 192k',
    bitrate: '192 kbps AAC',
    description: '约 5.5 MB/首，音质与起播速度兼顾',
  },
  {
    value: 'high',
    label: '高音质模式',
    shortLabel: '高音质 320k',
    bitrate: '320 kbps AAC',
    description: '约 9 MB/首，高码率有损流式播放',
  },
  {
    value: 'original',
    label: '原音质直出（桌面默认）',
    shortLabel: '原音质',
    bitrate: '无损原文件',
    description: '零转码直出原始 FLAC / WAV 等母带文件',
  },
]

/** `/api/system/config` 中 `stream` 段的运行态能力摘要。 */
export interface SystemStreamCapabilities {
  transcode_enabled: boolean
  transcode_available: boolean
  ffmpeg_version: string | null
  transcode_cache_max_bytes: number
  transcode_max_concurrency: number
  supported_qualities: StreamQuality[]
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

/**
 * 构造音频流 URL（供浏览器原生 `<audio>` 拉流播放，支持按需转码档位、HTTP Range 拖动与可选短期票据）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `quality`：可选音质档位（`saver` / `balanced` / `high` / `original`）
 *
 * # 返回值
 * - `string`：可直接赋值给 `audio.src` 的完整流地址
 */
export function buildSongStreamUrl(
  songId: number,
  quality?: StreamQuality,
): string {
  const base = getApiBaseUrl()
  const token = currentTicket()
  const params = new URLSearchParams()
  if (quality) {
    params.set('quality', quality)
  }
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/library/songs/${songId}/stream${qs ? `?${qs}` : ''}`
}

/**
 * 构造歌曲封面图片 URL。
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
  const base = getApiBaseUrl()
  const token = currentTicket()
  const params = new URLSearchParams({ size })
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
