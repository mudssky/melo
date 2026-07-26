import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  API_TOKEN_STORAGE_KEY,
  ApiClientError,
  apiGet,
  BASE_URL_STORAGE_KEY,
  buildAuthHeaders,
  clearStoredApiToken,
  clearUnauthorizedFlag,
  DEFAULT_MELO_BASE_URL,
  getBaseUrl,
  getStoredApiToken,
  isTauriRuntime,
  isUnauthorizedError,
  isUnauthorizedFlagSet,
  setStoredApiToken,
  setStoredBaseUrl,
  subscribeUnauthorized,
  UNAUTHORIZED_CODE,
  withApiTokenQuery,
} from '@/api/client'
import { songStreamUrl } from '@/api/library'
import { LIBRARY_WS_PATH, resolveWsUrl } from '@/api/ws'

describe('api token storage', () => {
  beforeEach(() => {
    localStorage.clear()
    clearUnauthorizedFlag()
  })

  afterEach(() => {
    localStorage.clear()
    clearUnauthorizedFlag()
    vi.restoreAllMocks()
  })

  it('round-trip set/get/clear melo.apiToken', () => {
    expect(getStoredApiToken()).toBeNull()
    setStoredApiToken('  secret-token  ')
    expect(localStorage.getItem(API_TOKEN_STORAGE_KEY)).toBe('secret-token')
    expect(getStoredApiToken()).toBe('secret-token')
    clearStoredApiToken()
    expect(getStoredApiToken()).toBeNull()
    expect(localStorage.getItem(API_TOKEN_STORAGE_KEY)).toBeNull()
  })

  it('buildAuthHeaders 注入 Bearer 且不覆盖显式 Authorization', () => {
    setStoredApiToken('abc')
    const headers = buildAuthHeaders({ Accept: 'application/json' })
    expect(headers.get('Authorization')).toBe('Bearer abc')

    const custom = buildAuthHeaders({ Authorization: 'Bearer custom' })
    expect(custom.get('Authorization')).toBe('Bearer custom')
  })

  it('apiGet 请求带 Authorization；401 标记 unauthorized 且 message 无 token', async () => {
    setStoredApiToken('super-secret-token-value')
    const fetchMock = vi.fn(async () => ({
      ok: false,
      status: 401,
      headers: new Headers({ 'content-type': 'application/json' }),
      json: async () => ({
        code: UNAUTHORIZED_CODE,
        msg: 'unauthorized',
        data: null,
      }),
    }))
    vi.stubGlobal('fetch', fetchMock)

    let notified = false
    const off = subscribeUnauthorized(() => {
      notified = true
    })

    await expect(apiGet('/api/library/songs')).rejects.toSatisfy(
      (error: unknown) => {
        expect(isUnauthorizedError(error)).toBe(true)
        expect(error).toBeInstanceOf(ApiClientError)
        if (error instanceof ApiClientError) {
          expect(error.message).toBe('unauthorized')
          expect(error.message.includes('super-secret')).toBe(false)
          expect(error.code).toBe(UNAUTHORIZED_CODE)
        }
        return true
      },
    )

    expect(notified).toBe(true)
    expect(isUnauthorizedFlagSet()).toBe(true)

    const init = fetchMock.mock.calls[0]?.[1] as RequestInit
    const headers = new Headers(init.headers)
    expect(headers.get('Authorization')).toBe('Bearer super-secret-token-value')
    off()
  })

  it('withApiTokenQuery 与 stream/ws URL 附加 token 查询参数', () => {
    setStoredApiToken('tok&en')
    expect(withApiTokenQuery('/api/x')).toBe('/api/x?token=tok%26en')
    expect(withApiTokenQuery('/api/x?a=1')).toBe('/api/x?a=1&token=tok%26en')
    expect(songStreamUrl(9)).toContain('/api/library/songs/9/stream')
    expect(songStreamUrl(9)).toContain('token=tok%26en')
    expect(resolveWsUrl(LIBRARY_WS_PATH)).toContain('token=tok%26en')
  })

  it('无 token 时不附加 query 与 Authorization', () => {
    clearStoredApiToken()
    expect(withApiTokenQuery('/api/x')).toBe('/api/x')
    expect(buildAuthHeaders().get('Authorization')).toBeNull()
    expect(songStreamUrl(1).includes('token=')).toBe(false)
  })

  it('setStoredBaseUrl 与 token 键独立', () => {
    setStoredBaseUrl('http://127.0.0.1:38123')
    setStoredApiToken('x')
    expect(localStorage.getItem(BASE_URL_STORAGE_KEY)).toBe(
      'http://127.0.0.1:38123',
    )
    expect(localStorage.getItem(API_TOKEN_STORAGE_KEY)).toBe('x')
  })
})

describe('Tauri desktop baseURL', () => {
  afterEach(() => {
    localStorage.clear()
    Reflect.deleteProperty(window, '__TAURI_INTERNALS__')
  })

  it('isTauriRuntime 检测内部标记', () => {
    expect(isTauriRuntime()).toBe(false)
    ;(window as Window & { __TAURI_INTERNALS__?: object }).__TAURI_INTERNALS__ =
      {}
    expect(isTauriRuntime()).toBe(true)
  })

  it('桌面壳默认 baseURL 为 38123（无 localStorage）', () => {
    ;(window as Window & { __TAURI_INTERNALS__?: object }).__TAURI_INTERNALS__ =
      {}
    expect(getBaseUrl()).toBe(DEFAULT_MELO_BASE_URL)
  })
})
