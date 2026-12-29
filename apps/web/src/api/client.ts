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

const BASE_URL_KEY = 'melo.v2.baseUrl'
const TOKEN_KEY = 'melo.v2.apiToken'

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
  const cleaned = token.trim()
  if (cleaned) {
    window.localStorage.setItem(TOKEN_KEY, cleaned)
  } else {
    window.localStorage.removeItem(TOKEN_KEY)
  }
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
  const client = createClient<paths>({
    baseUrl: getApiBaseUrl(),
    credentials: 'include',
  })
  client.use({
    onRequest({ request }) {
      const token = getApiToken()
      if (token) {
        request.headers.set('Authorization', `Bearer ${token}`)
      }
      return request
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
 * 构造音频流 URL（供浏览器原生 `<audio>` 拉流播放，支持 HTTP Range 拖动与可选 token）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 *
 * # 返回值
 * - `string`：可直接赋值给 `audio.src` 的完整流地址
 */
export function buildSongStreamUrl(songId: number): string {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const query = token ? `?token=${encodeURIComponent(token)}` : ''
  return `${base}/api/library/songs/${songId}/stream${query}`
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
  const token = getApiToken()
  const params = new URLSearchParams({ size })
  if (token) {
    params.set('token', token)
  }
  return `${base}/api/library/songs/${songId}/artwork?${params.toString()}`
}

/**
 * 构造 daemon WebSocket 订阅地址（自动将 http/https 转为 ws/wss 并携带可选 token）。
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
  const token = getApiToken()
  const sep = wsPath.includes('?') ? '&' : '?'
  return token
    ? `${wsBase}${wsPath}${sep}token=${encodeURIComponent(token)}`
    : `${wsBase}${wsPath}`
}
