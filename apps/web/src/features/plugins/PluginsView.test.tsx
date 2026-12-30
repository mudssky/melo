import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { PluginsView } from './PluginsView'

const mockGet = vi.fn()
const mockPost = vi.fn()
const mockPut = vi.fn()
const mockDelete = vi.fn()

vi.mock('../../api/client', async () => {
  const actual =
    await vi.importActual<typeof import('../../api/client')>('../../api/client')
  return {
    ...actual,
    createApiClient: () => ({
      GET: mockGet,
      POST: mockPost,
      PUT: mockPut,
      DELETE: mockDelete,
    }),
    installPluginZip: vi.fn(),
  }
})

function renderPluginsView() {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  const onNotify = vi.fn()
  const utils = render(
    <QueryClientProvider client={qc}>
      <PluginsView onNotify={onNotify} />
    </QueryClientProvider>,
  )
  return { ...utils, onNotify }
}

describe('PluginsView 插件管理与动态凭据配置', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGet.mockResolvedValue({
      data: {
        code: 0,
        msg: 'ok',
        data: {
          plugins: [
            {
              id: 'mock-scraper',
              name: 'Mock 刮削源',
              version: '1.0.0',
              description: '测试多源刮削与逐字歌词',
              author: 'melo',
              capabilities: ['metadata', 'lyrics'],
              allowed_domains: ['127.0.0.1'],
              enabled: true,
              priority: 50,
              config_schema: [
                {
                  key: 'cookie',
                  label: '平台 Cookie',
                  type: 'secret',
                  required: false,
                  description: '留空走游客态',
                  options: [],
                },
                {
                  key: 'region',
                  label: '地区',
                  type: 'select',
                  required: false,
                  description: '',
                  default: 'cn',
                  options: [
                    { value: 'cn', label: '中国大陆' },
                    { value: 'global', label: '全球' },
                  ],
                },
              ],
              config_values: { cookie: '', region: 'cn' },
              configured_secret_keys: ['cookie'],
              removable: true,
            },
          ],
          report: { loaded: ['mock-scraper'], failed: [] },
        },
      },
    })
  })

  it('展示插件能力徽章、已配凭据标记，并打开脱敏动态配置表单', async () => {
    renderPluginsView()
    expect(await screen.findByText('Mock 刮削源')).toBeInTheDocument()
    expect(screen.getByText('元数据/封面')).toBeInTheDocument()
    expect(screen.getByText('已配凭据')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /配置/ }))
    const cookieInput =
      await screen.findByPlaceholderText(/已配置（留空保持不变/)
    expect(cookieInput).toHaveAttribute('type', 'password')
    expect(cookieInput).toHaveValue('')

    mockPut.mockResolvedValueOnce({
      data: {
        code: 0,
        msg: 'ok',
        data: { id: 'mock-scraper', name: 'Mock 刮削源' },
      },
    })
    fireEvent.click(screen.getByRole('button', { name: '保存配置' }))

    await waitFor(() => {
      expect(mockPut).toHaveBeenCalledWith(
        '/api/plugins/{id}/state',
        expect.objectContaining({
          params: { path: { id: 'mock-scraper' } },
          body: { config: { cookie: null, region: 'cn' } },
        }),
      )
    })
  })

  it('支持启停插件开关与热重载按钮', async () => {
    mockPut.mockResolvedValueOnce({
      data: {
        code: 0,
        msg: 'ok',
        data: { id: 'mock-scraper', enabled: false },
      },
    })
    mockPost.mockResolvedValueOnce({
      data: {
        code: 0,
        msg: 'ok',
        data: { plugins: [], report: { loaded: [], failed: [] } },
      },
    })

    const { onNotify } = renderPluginsView()
    const toggle = await screen.findByRole('checkbox', {
      name: '启用插件 Mock 刮削源',
    })
    fireEvent.click(toggle)
    await waitFor(() => {
      expect(mockPut).toHaveBeenCalledWith(
        '/api/plugins/{id}/state',
        expect.objectContaining({
          body: { enabled: false, priority: undefined },
        }),
      )
    })

    fireEvent.click(screen.getByRole('button', { name: /热重载/ }))
    await waitFor(() => {
      expect(mockPost).toHaveBeenCalledWith('/api/plugins/reload')
      expect(onNotify).toHaveBeenCalledWith(
        expect.stringContaining('插件热重载完成'),
      )
    })
  })
})
