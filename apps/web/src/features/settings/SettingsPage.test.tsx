import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import type { ReactElement, ReactNode } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  API_TOKEN_STORAGE_KEY,
  BASE_URL_STORAGE_KEY,
  getBaseUrl,
  getStoredApiToken,
  getStoredBaseUrl,
} from '@/api/client'
import { ConnectionForm } from '@/features/settings/ConnectionForm'
import { SettingsPage } from '@/features/settings/SettingsPage'
import {
  I18nProvider,
  LOCALE_STORAGE_KEY,
  lookupMessage,
  resolveDefaultLocale,
} from '@/i18n'
import en from '@/i18n/en.json'
import zhCN from '@/i18n/zh-CN.json'

/**
 * 测试包装：Query + I18n。
 *
 * @param props 子节点与初始 locale
 * @returns 包装节点
 */
function TestProviders({
  children,
  initialLocale = 'en',
}: {
  children: ReactNode
  initialLocale?: 'en' | 'zh-CN'
}) {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        retry: false,
      },
    },
  })

  return (
    <QueryClientProvider client={client}>
      <I18nProvider initialLocale={initialLocale}>{children}</I18nProvider>
    </QueryClientProvider>
  )
}

/**
 * 带 Provider 渲染。
 *
 * @param ui 待渲染节点
 * @param initialLocale 初始语言
 * @returns RTL 结果
 */
function renderWithProviders(
  ui: ReactElement,
  initialLocale: 'en' | 'zh-CN' = 'en',
) {
  return render(ui, {
    wrapper: ({ children }) => (
      <TestProviders initialLocale={initialLocale}>{children}</TestProviders>
    ),
  })
}

/**
 * 构造统一 envelope 的 fetch mock。
 *
 * @param handlers 按 URL 子串匹配的响应工厂
 * @returns vi mock
 */
function mockFetchByUrl(
  handlers: Array<{
    match: string | RegExp
    body: unknown
    ok?: boolean
    status?: number
  }>,
) {
  return vi.fn(async (input: RequestInfo | URL) => {
    const url = String(input)
    const hit = handlers.find((handler) =>
      typeof handler.match === 'string'
        ? url.includes(handler.match)
        : handler.match.test(url),
    )
    if (!hit) {
      return {
        ok: false,
        status: 404,
        json: async () => ({ code: 404, msg: `no mock for ${url}` }),
      }
    }
    return {
      ok: hit.ok ?? true,
      status: hit.status ?? 200,
      json: async () => hit.body,
    }
  })
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  localStorage.clear()
})

beforeEach(() => {
  localStorage.clear()
})

describe('i18n locale', () => {
  it('resolveDefaultLocale 将中文浏览器语言映射到 zh-CN', () => {
    expect(resolveDefaultLocale('zh-CN')).toBe('zh-CN')
    expect(resolveDefaultLocale('zh')).toBe('zh-CN')
    expect(resolveDefaultLocale('en-US')).toBe('en')
  })

  it('lookupMessage 能读取命名空间文案', () => {
    expect(lookupMessage(en, 'settings.title')).toBe('Settings')
    expect(lookupMessage(zhCN as typeof en, 'settings.title')).toBe('设置')
  })

  it('LocaleSwitch 切换后标题文案变化并写入 localStorage', async () => {
    vi.stubGlobal(
      'fetch',
      mockFetchByUrl([
        {
          match: '/api/system/health',
          body: {
            code: 0,
            msg: 'ok',
            data: { status: 'ok', instance_id: 'inst-1' },
          },
        },
        {
          match: '/api/system/config',
          body: {
            code: 0,
            msg: 'ok',
            data: {
              daemon: { host: '127.0.0.1', base_port: 38123 },
            },
          },
        },
      ]),
    )

    renderWithProviders(<SettingsPage />, 'en')

    expect(screen.getByTestId('settings-page')).toBeInTheDocument()
    expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
      'Settings',
    )
    expect(screen.getByTestId('locale-option-en')).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    fireEvent.click(screen.getByTestId('locale-option-zh-CN'))

    await waitFor(() => {
      expect(screen.getByRole('heading', { level: 1 })).toHaveTextContent(
        '设置',
      )
    })
    expect(localStorage.getItem(LOCALE_STORAGE_KEY)).toBe('zh-CN')
    expect(screen.getByTestId('locale-option-zh-CN')).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(screen.getByTestId('save-connection-button')).toHaveTextContent(
      '保存',
    )
  })
})

describe('ConnectionForm persistence', () => {
  it('保存 base URL 到 melo.baseUrl 并影响 getBaseUrl', async () => {
    const fetchMock = mockFetchByUrl([
      {
        match: '/api/system/health',
        body: {
          code: 0,
          msg: 'ok',
          data: { status: 'ok', instance_id: 'probe-1' },
        },
      },
    ])
    vi.stubGlobal('fetch', fetchMock)

    renderWithProviders(<ConnectionForm />)

    const input = screen.getByTestId('base-url-input')
    fireEvent.change(input, {
      target: { value: 'http://127.0.0.1:39000' },
    })
    fireEvent.click(screen.getByTestId('save-connection-button'))

    await waitFor(() => {
      expect(localStorage.getItem(BASE_URL_STORAGE_KEY)).toBe(
        'http://127.0.0.1:39000',
      )
    })
    expect(getStoredBaseUrl()).toBe('http://127.0.0.1:39000')
    expect(getBaseUrl()).toBe('http://127.0.0.1:39000')
    expect(screen.getByTestId('connection-feedback')).toHaveTextContent('Saved')
  })

  it('测试连接会对草稿 URL 发起 health 请求', async () => {
    const fetchMock = mockFetchByUrl([
      {
        match: 'http://10.0.0.2:38123/api/system/health',
        body: {
          code: 0,
          msg: 'ok',
          data: { status: 'ok', instance_id: 'remote-daemon' },
        },
      },
    ])
    vi.stubGlobal('fetch', fetchMock)

    renderWithProviders(<ConnectionForm />)

    fireEvent.change(screen.getByTestId('base-url-input'), {
      target: { value: 'http://10.0.0.2:38123/' },
    })
    fireEvent.click(screen.getByTestId('test-connection-button'))

    await waitFor(() => {
      expect(screen.getByTestId('connection-feedback')).toHaveTextContent(
        'Connected',
      )
    })
    expect(fetchMock).toHaveBeenCalled()
    const calledUrl = String(fetchMock.mock.calls[0]?.[0])
    expect(calledUrl).toBe('http://10.0.0.2:38123/api/system/health')
    // 未点保存时不应写入 localStorage；浏览器默认同源空串
    expect(localStorage.getItem(BASE_URL_STORAGE_KEY)).toBeNull()
    expect(getBaseUrl()).toBe('')
  })
})

describe('ConnectionForm API token', () => {
  it('保存 token 到 melo.apiToken 且反馈不含 token 明文', async () => {
    const fetchMock = mockFetchByUrl([
      {
        match: '/api/system/health',
        body: {
          code: 0,
          msg: 'ok',
          data: { status: 'ok', instance_id: 'probe-1' },
        },
      },
    ])
    vi.stubGlobal('fetch', fetchMock)

    renderWithProviders(<ConnectionForm />)

    const secret = 'unit-test-secret-token-xyz'
    fireEvent.change(screen.getByTestId('api-token-input'), {
      target: { value: secret },
    })
    fireEvent.click(screen.getByTestId('save-connection-button'))

    await waitFor(() => {
      expect(localStorage.getItem(API_TOKEN_STORAGE_KEY)).toBe(secret)
    })
    expect(getStoredApiToken()).toBe(secret)
    const feedback = screen.getByTestId('connection-feedback')
    expect(feedback).toHaveTextContent('Saved')
    expect(feedback.textContent?.includes(secret)).toBe(false)
  })

  it('清除凭证移除 melo.apiToken', async () => {
    localStorage.setItem(API_TOKEN_STORAGE_KEY, 'to-clear')
    renderWithProviders(<ConnectionForm />)
    fireEvent.click(screen.getByTestId('clear-token-button'))
    await waitFor(() => {
      expect(localStorage.getItem(API_TOKEN_STORAGE_KEY)).toBeNull()
    })
    expect(getStoredApiToken()).toBeNull()
    expect(screen.getByTestId('connection-feedback').textContent).not.toContain(
      'to-clear',
    )
  })
})
