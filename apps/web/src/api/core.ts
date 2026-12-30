import createClient from 'openapi-fetch'
import type { paths } from './schema.d.ts'

const BASE_URL_KEY = 'melo.v2.baseUrl'
const TOKEN_KEY = 'melo.v2.apiToken'
let transientSession: { base: string; token: string } | undefined

// 仅在内存中保存短期只读票据，切换连接或令牌时立即失效。
let media:
  | { base: string; bearer: string; ticket: string; refreshAt: number }
  | undefined

/** 读取当前内存中的有效短期媒体票据（仅限 `api/` 内部子模块使用）。 */
export function getCurrentMediaTicket(): string {
  return media &&
    media.base === getApiBaseUrl() &&
    media.bearer === getApiToken() &&
    Date.now() < media.refreshAt
    ? media.ticket
    : ''
}

/** 首次播放、后台休眠唤醒或 Range 读取失败时刷新媒体凭证。 */
export async function ensureMediaTicket(force = false): Promise<void> {
  if (!getApiToken() || (!force && getCurrentMediaTicket())) return
  const result = await createApiClient().GET('/api/auth/status')
  const status = unwrapApiData(result)
  if (
    status.auth_enabled &&
    (!status.authenticated || !getCurrentMediaTicket())
  ) {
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
    typeof window !== 'undefined' && window.__TAURI_INTERNALS__ !== undefined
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
  const token = getCurrentMediaTicket()
  const sep = wsPath.includes('?') ? '&' : '?'
  return token
    ? `${wsBase}${wsPath}${sep}token=${encodeURIComponent(token)}`
    : `${wsBase}${wsPath}`
}
