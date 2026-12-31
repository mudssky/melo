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
    expect((await screen.findAllByText('Mock 刮削源')).length).toBeGreaterThan(
      0,
    )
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

  it('通过弹窗试搜并自动预加载前 3 条候选详情（无需手动点展开）', async () => {
    window.localStorage.removeItem('melo.scrape.preloadCount')
    mockPost.mockImplementation(
      async (path: string, opts?: { body?: { external_id?: string } }) => {
        if (path === '/api/plugins/scrape/search') {
          return {
            data: {
              code: 0,
              msg: 'ok',
              data: {
                candidates: [
                  {
                    plugin_id: 'mock-scraper',
                    plugin_name: 'Mock 刮削源',
                    match_score: 0.99,
                    external_id: 'track-1',
                    title: '七里香',
                    artist: '周杰伦',
                    album: '七里香',
                    year: 2004,
                    duration_seconds: 299,
                    cover_url: 'https://127.0.0.1/cover1.jpg',
                  },
                  {
                    plugin_id: 'mock-scraper',
                    plugin_name: 'Mock 刮削源',
                    match_score: 0.95,
                    external_id: 'track-2',
                    title: '七里香 (Live)',
                    artist: '周杰伦',
                    album: '无与伦比',
                    year: 2005,
                    duration_seconds: 305,
                    cover_url: 'https://127.0.0.1/cover2.jpg',
                  },
                  {
                    plugin_id: 'mock-scraper',
                    plugin_name: 'Mock 刮削源',
                    match_score: 0.9,
                    external_id: 'track-3',
                    title: '七里香 (伴奏)',
                    artist: '周杰伦',
                    album: '七里香',
                    year: 2004,
                    duration_seconds: 299,
                    cover_url: 'https://127.0.0.1/cover3.jpg',
                  },
                  {
                    plugin_id: 'mock-scraper',
                    plugin_name: 'Mock 刮削源',
                    match_score: 0.85,
                    external_id: 'track-4',
                    title: '七里香 (翻唱)',
                    artist: '翻唱艺人',
                    album: '合集',
                    year: 2020,
                    duration_seconds: 280,
                    cover_url: 'https://127.0.0.1/cover4.jpg',
                  },
                ],
                errors: [],
              },
            },
          }
        }
        if (path === '/api/plugins/scrape/resolve') {
          const ext = opts?.body?.external_id ?? 'track-1'
          return {
            data: {
              code: 0,
              msg: 'ok',
              data: {
                selected_lyrics_plugin_id: 'mock-scraper',
                cover_preview_data_url: `data:image/png;base64,${ext}`,
                cover_mime: 'image/png',
                cover_width: 800,
                cover_height: 800,
                lyrics_candidates: [
                  {
                    format: 'yrc',
                    verbatim_lyrics: `[0,1000](0,500,0)窗外的麻雀-${ext}`,
                    synced_lyrics: `[00:00.00]窗外的麻雀-${ext}`,
                  },
                ],
                errors: [],
              },
            },
          }
        }
        throw new Error(`unexpected POST ${path}`)
      },
    )

    renderPluginsView()
    expect(await screen.findByText('Mock 刮削源')).toBeInTheDocument()

    // 打开居中试搜弹窗
    fireEvent.click(screen.getByRole('button', { name: /试搜测试/ }))
    const titleInput = await screen.findByPlaceholderText(/输入歌名/)
    fireEvent.change(titleInput, { target: { value: '七里香' } })
    fireEvent.click(screen.getByRole('button', { name: /试搜刮削/ }))

    // 无需手动点预览，右侧直接展示首条高清封面尺寸与逐字歌词
    expect(await screen.findByText(/800×800/)).toBeInTheDocument()
    expect(screen.getByText(/窗外的麻雀-track-1/)).toBeInTheDocument()

    // 确认只自动预加载前 3 条（第 4 条保持懒加载）
    await waitFor(() => {
      const resolveCalls = mockPost.mock.calls.filter(
        ([p]) => p === '/api/plugins/scrape/resolve',
      )
      expect(resolveCalls).toHaveLength(3)
    })
  })

  it('调整多个同默认优先级插件时规范化顺位，避免挤乱其余源', async () => {
    mockGet.mockResolvedValueOnce({
      data: {
        code: 0,
        msg: 'ok',
        data: {
          plugins: [
            {
              id: 'alpha',
              name: 'Alpha 源',
              version: '1.0.0',
              description: '',
              capabilities: ['metadata'],
              allowed_domains: [],
              enabled: true,
              priority: 100,
              config_schema: [],
              config_values: {},
              configured_secret_keys: [],
              removable: false,
            },
            {
              id: 'beta',
              name: 'Beta 源',
              version: '1.0.0',
              description: '',
              capabilities: ['metadata'],
              allowed_domains: [],
              enabled: true,
              priority: 100,
              config_schema: [],
              config_values: {},
              configured_secret_keys: [],
              removable: false,
            },
            {
              id: 'gamma',
              name: 'Gamma 源',
              version: '1.0.0',
              description: '',
              capabilities: ['metadata'],
              allowed_domains: [],
              enabled: true,
              priority: 100,
              config_schema: [],
              config_values: {},
              configured_secret_keys: [],
              removable: false,
            },
          ],
          report: { loaded: ['alpha', 'beta', 'gamma'], failed: [] },
        },
      },
    })
    mockPut.mockResolvedValue({
      data: { code: 0, msg: 'ok', data: {} },
    })

    renderPluginsView()
    expect(await screen.findByText('Gamma 源')).toBeInTheDocument()

    // 把排第 3 的 Gamma 置顶，三个源应被规范化为 gamma=10, alpha=20, beta=30
    fireEvent.click(screen.getByRole('button', { name: '置顶 Gamma 源' }))

    await waitFor(() => {
      expect(mockPut).toHaveBeenCalledWith(
        '/api/plugins/{id}/state',
        expect.objectContaining({
          params: { path: { id: 'gamma' } },
          body: { priority: 10 },
        }),
      )
      expect(mockPut).toHaveBeenCalledWith(
        '/api/plugins/{id}/state',
        expect.objectContaining({
          params: { path: { id: 'alpha' } },
          body: { priority: 20 },
        }),
      )
      expect(mockPut).toHaveBeenCalledWith(
        '/api/plugins/{id}/state',
        expect.objectContaining({
          params: { path: { id: 'beta' } },
          body: { priority: 30 },
        }),
      )
    })
  })
})
