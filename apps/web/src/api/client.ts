import type { ApiResponse } from './types'

/** 未配置环境变量时的默认 daemon 地址。 */
export const DEFAULT_MELO_BASE_URL = 'http://127.0.0.1:38123'
/** localStorage 中用户配置的 daemon base URL 键名。 */
export const BASE_URL_STORAGE_KEY = 'melo.baseUrl'

/**
 * API 业务错误（HTTP 成功但 envelope code != 0，或传输层失败）。
 */
export class ApiClientError extends Error {
  /**
   * @param code 业务或 HTTP 状态码
   * @param message 错误说明
   */
  constructor(
    readonly code: number,
    message: string,
  ) {
    super(message)
    this.name = 'ApiClientError'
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
 */
export function setStoredBaseUrl(url: string): void {
  const normalized = url.trim().replace(/\/$/, '')
  localStorage.setItem(BASE_URL_STORAGE_KEY, normalized)
}

/**
 * 解析 API 客户端 baseURL。
 *
 * 优先级：localStorage `melo.baseUrl` > `VITE_MELO_BASE_URL` > 默认 `http://127.0.0.1:38123`。
 * 开发态若希望走 Vite proxy，可将 `VITE_MELO_BASE_URL` 设为空字符串，且不写入 localStorage。
 *
 * @returns 去掉尾部斜杠后的 baseURL
 */
export function getBaseUrl(): string {
  const stored = getStoredBaseUrl()
  if (stored !== null) {
    return stored
  }
  const envValue = import.meta.env.VITE_MELO_BASE_URL
  if (typeof envValue === 'string') {
    return envValue.replace(/\/$/, '')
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
 * 解包 `ApiResponse<T>`：仅当 `code === 0` 时返回 `data`。
 *
 * @param body 原始响应体
 * @returns 业务数据
 * @throws {ApiClientError} 业务失败时抛出
 */
export function unwrapApiResponse<T>(body: ApiResponse<T>): T {
  if (body.code !== 0) {
    throw new ApiClientError(body.code, body.msg || `API error ${body.code}`)
  }
  return body.data as T
}

/**
 * 发送 JSON GET 请求并解包统一响应壳。
 *
 * @param path API 路径
 * @param init 可选 fetch 配置
 * @returns 解包后的业务数据
 */
export async function apiGet<T>(path: string, init?: RequestInit): Promise<T> {
  const response = await fetch(resolveUrl(path), {
    ...init,
    method: 'GET',
    headers: {
      Accept: 'application/json',
      ...init?.headers,
    },
  })

  if (!response.ok) {
    throw new ApiClientError(response.status, `HTTP ${response.status}`)
  }

  const body = (await response.json()) as ApiResponse<T>
  return unwrapApiResponse(body)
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
  const headers: Record<string, string> = {
    Accept: 'application/json',
    ...(init?.headers as Record<string, string> | undefined),
  }

  const requestInit: RequestInit = {
    ...init,
    method: 'POST',
    headers,
  }

  if (payload !== undefined) {
    headers['Content-Type'] = 'application/json'
    requestInit.headers = headers
    requestInit.body = JSON.stringify(payload)
  }

  const response = await fetch(resolveUrl(path), requestInit)

  if (!response.ok) {
    throw new ApiClientError(response.status, `HTTP ${response.status}`)
  }

  const envelope = (await response.json()) as ApiResponse<T>
  return unwrapApiResponse(envelope)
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
  const response = await fetch(resolveUrl(path), {
    ...init,
    method: 'DELETE',
    headers: {
      Accept: 'application/json',
      ...init?.headers,
    },
  })

  if (!response.ok) {
    throw new ApiClientError(response.status, `HTTP ${response.status}`)
  }

  const body = (await response.json()) as ApiResponse<T>
  return unwrapApiResponse(body)
}
