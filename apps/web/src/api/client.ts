import type { ApiResponse } from './types'

/** Node/测试等非浏览器场景的默认 daemon 地址。 */
export const DEFAULT_MELO_BASE_URL = 'http://127.0.0.1:38123'
/** localStorage 中用户配置的 daemon base URL 键名。 */
export const BASE_URL_STORAGE_KEY = 'melo.baseUrl'
/** localStorage 中 API Bearer token 键名（与 design 契约固定，勿改）。 */
export const API_TOKEN_STORAGE_KEY = 'melo.apiToken'
/** 业务 envelope 未授权码（与 daemon ApiError::unauthorized 对齐）。 */
export const UNAUTHORIZED_CODE = 1401

/**
 * 判断 host 是否为回环地址。
 *
 * @param hostname 主机名
 * @returns 是否 loopback
 */
export function isLoopbackHost(hostname: string): boolean {
  const host = hostname.trim().toLowerCase()
  return (
    host === 'localhost' ||
    host === '127.0.0.1' ||
    host === '::1' ||
    host === '[::1]'
  )
}

/**
 * 判断 URL 是否指向回环。
 *
 * @param url 绝对或带 host 的 URL
 * @returns 是否 loopback
 */
export function isLoopbackUrl(url: string): boolean {
  try {
    const parsed = new URL(url, 'http://127.0.0.1')
    return isLoopbackHost(parsed.hostname)
  } catch {
    return false
  }
}

/** API 错误原因分类。 */
export type ApiErrorReason = 'unauthorized' | 'http' | 'business'

/**
 * API 业务错误（HTTP 成功但 envelope code != 0，或传输层失败）。
 * message 永不包含 token 明文。
 */
export class ApiClientError extends Error {
  /**
   * @param code 业务或 HTTP 状态码
   * @param message 错误说明（不得含 token）
   * @param reason 错误分类
   */
  constructor(
    readonly code: number,
    message: string,
    readonly reason: ApiErrorReason = 'business',
  ) {
    super(message)
    this.name = 'ApiClientError'
  }
}

/**
 * 是否为未授权错误。
 *
 * @param error 未知错误
 * @returns 是否 unauthorized
 */
export function isUnauthorizedError(error: unknown): boolean {
  return error instanceof ApiClientError && error.reason === 'unauthorized'
}

type UnauthorizedListener = () => void

const unauthorizedListeners = new Set<UnauthorizedListener>()
let unauthorizedFlag = false

/**
 * 订阅全局 401 / code=1401 事件（用于设置引导横幅）。
 *
 * @param listener 回调
 * @returns 取消订阅
 */
export function subscribeUnauthorized(
  listener: UnauthorizedListener,
): () => void {
  unauthorizedListeners.add(listener)
  return () => {
    unauthorizedListeners.delete(listener)
  }
}

/**
 * 当前是否处于未授权提示态。
 *
 * @returns 是否需要引导配置 token
 */
export function isUnauthorizedFlagSet(): boolean {
  return unauthorizedFlag
}

/**
 * 清除未授权提示（保存/清除 token 后调用）。
 *
 * @returns 无
 */
export function clearUnauthorizedFlag(): void {
  unauthorizedFlag = false
}

/**
 * 标记未授权并通知订阅者。不记录 token。
 *
 * @returns 无
 */
function markUnauthorized(): void {
  unauthorizedFlag = true
  for (const listener of unauthorizedListeners) {
    listener()
  }
}

/**
 * 读取 localStorage 中用户保存的 base URL。
 *
 * @returns 去掉尾部斜杠的 URL；未配置或不可用时返回 null
 */
export function getStoredBaseUrl(): string | null {
  if (typeof localStorage === 'undefined') {
    return null
  }
  try {
    const raw = localStorage.getItem(BASE_URL_STORAGE_KEY)
    if (raw === null) {
      return null
    }
    const trimmed = raw.trim().replace(/\/$/, '')
    return trimmed.length > 0 ? trimmed : null
  } catch {
    // 隐私模式等场景下 localStorage 可能不可用
    return null
  }
}

/**
 * 将 daemon base URL 持久化到 localStorage。
 *
 * @param url 用户输入的 base URL
 * @returns 无
 */
export function setStoredBaseUrl(url: string): void {
  const normalized = url.trim().replace(/\/$/, '')
  localStorage.setItem(BASE_URL_STORAGE_KEY, normalized)
}

/**
 * 读取持久化的 API token。
 *
 * @returns 非空 token；未配置时 null
 */
export function getStoredApiToken(): string | null {
  if (typeof localStorage === 'undefined') {
    return null
  }
  try {
    const raw = localStorage.getItem(API_TOKEN_STORAGE_KEY)
    if (raw === null) {
      return null
    }
    const trimmed = raw.trim()
    return trimmed.length > 0 ? trimmed : null
  } catch {
    return null
  }
}

/**
 * 持久化 API token（空串等价于清除）。
 *
 * @param token 用户输入的 token
 * @returns 无
 */
export function setStoredApiToken(token: string): void {
  const trimmed = token.trim()
  if (trimmed.length === 0) {
    clearStoredApiToken()
    return
  }
  localStorage.setItem(API_TOKEN_STORAGE_KEY, trimmed)
  clearUnauthorizedFlag()
}

/**
 * 清除持久化 API token。
 *
 * @returns 无
 */
export function clearStoredApiToken(): void {
  try {
    localStorage.removeItem(API_TOKEN_STORAGE_KEY)
  } catch {
    // 忽略
  }
  clearUnauthorizedFlag()
}

/**
 * 是否运行在 Tauri WebView（桌面壳）。
 *
 * @returns boolean
 */
export function isTauriRuntime(): boolean {
  if (typeof window === 'undefined') {
    return false
  }
  const w = window as Window & {
    __TAURI_INTERNALS__?: unknown
    __TAURI__?: unknown
  }
  return Boolean(w.__TAURI_INTERNALS__ || w.__TAURI__)
}

/**
 * 解析 API 客户端 baseURL。
 *
 * 优先级：localStorage `melo.baseUrl` > `VITE_MELO_BASE_URL` >
 * Tauri 默认 38123 > 浏览器默认同源空串（Vite proxy）> Node 默认 38123。
 *
 * @returns 去掉尾部斜杠后的 baseURL；空串表示同源相对路径
 */
export function getBaseUrl(): string {
  const stored = getStoredBaseUrl()
  if (stored !== null) {
    if (
      typeof window !== 'undefined' &&
      isLoopbackUrl(stored) &&
      !isLoopbackHost(window.location.hostname)
    ) {
      return ''
    }
    return stored
  }
  const envValue = import.meta.env.VITE_MELO_BASE_URL
  if (typeof envValue === 'string' && envValue.length > 0) {
    return envValue.replace(/\/$/, '')
  }
  // 桌面壳：asset/自定义协议下不能走空 base 的相对 /api
  if (typeof window !== 'undefined' && isTauriRuntime()) {
    return DEFAULT_MELO_BASE_URL
  }
  if (typeof window !== 'undefined') {
    return ''
  }
  return DEFAULT_MELO_BASE_URL
}

/**
 * 拼接绝对请求 URL。
 *
 * @param path API 路径（建议以 `/` 开头）
 * @returns 完整 URL 或相对路径（base 为空时）
 */
export function resolveUrl(path: string): string {
  const base = getBaseUrl()
  const normalized = path.startsWith('/') ? path : `/${path}`
  if (!base) {
    return normalized
  }
  return `${base}${normalized}`
}

/**
 * 若已配置 token，则在 URL 上附加 `token` 查询参数（HTMLAudio stream / 无法自定义头时使用）。
 * 不把 token 写入日志。
 *
 * @param url 原始 URL
 * @returns 可能带 query 的 URL
 */
export function withApiTokenQuery(url: string): string {
  const token = getStoredApiToken()
  if (!token) {
    return url
  }
  const hashIndex = url.indexOf('#')
  const beforeHash = hashIndex >= 0 ? url.slice(0, hashIndex) : url
  const hash = hashIndex >= 0 ? url.slice(hashIndex) : ''
  const sep = beforeHash.includes('?') ? '&' : '?'
  return `${beforeHash}${sep}token=${encodeURIComponent(token)}${hash}`
}

/**
 * 合并请求头并注入 Authorization Bearer（token 非空且调用方未显式设置时）。
 *
 * @param extra 额外头
 * @returns Headers
 */
export function buildAuthHeaders(extra?: HeadersInit): Headers {
  const headers = new Headers(extra)
  if (!headers.has('Accept')) {
    headers.set('Accept', 'application/json')
  }
  const token = getStoredApiToken()
  if (token && !headers.has('Authorization')) {
    headers.set('Authorization', `Bearer ${token}`)
  }
  return headers
}

/**
 * 将 HTTP 失败或 envelope 失败转为 ApiClientError，并处理 401/1401。
 *
 * @param status HTTP 状态
 * @param body 可选 envelope
 * @returns never（总是抛）
 */
function throwFromHttpFailure(
  status: number,
  body?: ApiResponse<unknown> | null,
): never {
  if (status === 401 || body?.code === UNAUTHORIZED_CODE) {
    markUnauthorized()
    throw new ApiClientError(
      body?.code === UNAUTHORIZED_CODE ? UNAUTHORIZED_CODE : 401,
      'unauthorized',
      'unauthorized',
    )
  }
  if (body && body.code !== 0) {
    if (body.code === UNAUTHORIZED_CODE) {
      markUnauthorized()
      throw new ApiClientError(
        UNAUTHORIZED_CODE,
        'unauthorized',
        'unauthorized',
      )
    }
    throw new ApiClientError(
      body.code,
      body.msg || `API error ${body.code}`,
      'business',
    )
  }
  throw new ApiClientError(status, `HTTP ${status}`, 'http')
}

/**
 * 解包 `ApiResponse<T>`：仅当 `code === 0` 时返回 `data`。
 *
 * @param body 原始响应体
 * @returns 业务数据
 * @throws {ApiClientError} 业务失败时抛出
 */
export function unwrapApiResponse<T>(body: ApiResponse<T>): T {
  if (body.code !== 0) {
    if (body.code === UNAUTHORIZED_CODE) {
      markUnauthorized()
      throw new ApiClientError(
        UNAUTHORIZED_CODE,
        'unauthorized',
        'unauthorized',
      )
    }
    throw new ApiClientError(
      body.code,
      body.msg || `API error ${body.code}`,
      'business',
    )
  }
  return body.data as T
}

/**
 * 统一 JSON 请求：注入 Bearer、解包 envelope、映射 401。
 *
 * @param path API 路径
 * @param init fetch 配置
 * @returns 业务数据
 */
async function apiRequestJson<T>(path: string, init?: RequestInit): Promise<T> {
  const headers = buildAuthHeaders(init?.headers)
  const response = await fetch(resolveUrl(path), {
    ...init,
    headers,
  })

  let body: ApiResponse<T> | null = null
  const contentType =
    typeof response.headers?.get === 'function'
      ? (response.headers.get('content-type') ?? '')
      : ''
  // 测试 mock 可能无 headers；缺省按 JSON envelope 尝试解析
  const shouldParseJson =
    contentType.includes('application/json') || contentType.length === 0
  if (shouldParseJson && typeof response.json === 'function') {
    try {
      body = (await response.json()) as ApiResponse<T>
    } catch {
      body = null
    }
  }

  if (!response.ok) {
    throwFromHttpFailure(response.status, body)
  }

  if (!body) {
    throw new ApiClientError(response.status, 'invalid_json_response', 'http')
  }

  return unwrapApiResponse(body)
}

/**
 * 发送 JSON GET 请求并解包统一响应壳。
 *
 * @param path API 路径
 * @param init 可选 fetch 配置
 * @returns 解包后的业务数据
 */
export async function apiGet<T>(path: string, init?: RequestInit): Promise<T> {
  return apiRequestJson<T>(path, {
    ...init,
    method: 'GET',
  })
}

/**
 * 发送 JSON POST 请求并解包统一响应壳。
 *
 * @param path API 路径
 * @param payload 请求体；`undefined` 时不发送 body
 * @param init 可选 fetch 配置
 * @returns 解包后的业务数据
 */
export async function apiPost<T>(
  path: string,
  payload?: unknown,
  init?: RequestInit,
): Promise<T> {
  const headers = buildAuthHeaders(init?.headers)
  if (payload !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json')
  }
  const requestInit: RequestInit = {
    ...init,
    method: 'POST',
    headers,
  }
  if (payload !== undefined) {
    requestInit.body = JSON.stringify(payload)
  }
  return apiRequestJson<T>(path, requestInit)
}

/**
 * 发送 JSON DELETE 请求并解包统一响应壳。
 *
 * @param path API 路径
 * @param init 可选 fetch 配置
 * @returns 解包后的业务数据
 */
export async function apiDelete<T>(
  path: string,
  init?: RequestInit,
): Promise<T> {
  return apiRequestJson<T>(path, {
    ...init,
    method: 'DELETE',
  })
}
