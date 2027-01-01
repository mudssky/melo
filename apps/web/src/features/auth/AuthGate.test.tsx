import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AuthGate } from './AuthGate'

const mockIsTauriDesktop = vi.fn(() => true)
const mockGetApiBaseUrl = vi.fn(() => 'http://melo.example.local')
const mockGetApiToken = vi.fn(() => 'demo-token')
const mockSetApiBaseUrl = vi.fn()
const mockSetApiToken = vi.fn()
const mockSetLoginToken = vi.fn()
const mockApiGet = vi.fn()
const mockApiPost = vi.fn()
const mockGetDesktopPrefs = vi.fn()
const mockGetDesktopDaemonBaseUrl = vi.fn()

vi.mock('../../api/client', () => ({
  createApiClient: () => ({
    GET: (...args: unknown[]) => mockApiGet(...args),
    POST: (...args: unknown[]) => mockApiPost(...args),
  }),
  getApiBaseUrl: () => mockGetApiBaseUrl(),
  getApiToken: () => mockGetApiToken(),
  isTauriDesktop: () => mockIsTauriDesktop(),
  setApiBaseUrl: (...args: unknown[]) => mockSetApiBaseUrl(...args),
  setApiToken: (...args: unknown[]) => mockSetApiToken(...args),
  setLoginToken: (...args: unknown[]) => mockSetLoginToken(...args),
  unwrapApiData: (resp: { data?: { data?: unknown }; error?: unknown }) => {
    if (resp.error) throw resp.error
    return resp.data?.data
  },
}))

vi.mock('../../desktop/bridge', () => ({
  getDesktopPrefs: () => mockGetDesktopPrefs(),
  getDesktopDaemonBaseUrl: () => mockGetDesktopDaemonBaseUrl(),
}))

function renderGate(onOpenSettings = vi.fn()) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={qc}>
      <AuthGate onOpenSettings={onOpenSettings}>
        <div>MAIN_APP_READY</div>
      </AuthGate>
    </QueryClientProvider>,
  )
}

describe('AuthGate desktop startup resilience', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockIsTauriDesktop.mockReturnValue(true)
    mockGetDesktopDaemonBaseUrl.mockResolvedValue('http://127.0.0.1:38123')
    mockGetDesktopPrefs.mockResolvedValue({
      close_to_tray: true,
      window_memory_policy: 'hide_to_tray',
      idle_destroy_minutes: 15,
      close_lyrics_on_webui_mode: false,
      connection_mode: 'remote',
      active_profile_id: 'srv-1',
      remote_profiles: [
        {
          id: 'srv-1',
          name: 'NAS',
          base_url: 'http://melo.example.local',
          token: 'desktop-saved-key',
          cache_quality: 'original',
          cache_format: 'original',
          max_auto_cache_bytes: 1024,
        },
      ],
      main_bounds: null,
      mini_position: null,
      lyrics_position: null,
    })
  })

  afterEach(() => {
    vi.useRealTimers()
    cleanup()
  })

  it('桌面端先从 desktop.json 同步远端配置再请求 /api/auth/status 并放行主界面', async () => {
    mockApiGet.mockResolvedValue({
      data: { data: { auth_enabled: true, authenticated: true } },
    })

    renderGate()

    await screen.findByText('MAIN_APP_READY')
    expect(mockSetApiBaseUrl).toHaveBeenCalledWith('http://melo.example.local')
    expect(mockSetApiToken).toHaveBeenCalledWith('desktop-saved-key')
    expect(mockApiGet).toHaveBeenCalledWith(
      '/api/auth/status',
      expect.objectContaining({ signal: expect.any(AbortSignal) }),
    )
  })

  it('连接请求网络异常或超时时立即放行进入主界面，不卡死在连接页', async () => {
    mockApiGet.mockRejectedValue(new Error('network timeout'))

    renderGate()

    await screen.findByText('MAIN_APP_READY')
  })

  it('连接超过 1.2 秒时展示跳过按钮，点击后立刻进入主界面并跳转设置', async () => {
    vi.useFakeTimers()
    mockApiGet.mockImplementation(() => new Promise(() => {}))
    const onOpenSettings = vi.fn()

    renderGate(onOpenSettings)
    expect(screen.getByText('正在连接 Melo 服务…')).toBeTruthy()

    await act(async () => {
      vi.advanceTimersByTime(1300)
    })

    const skipBtn = screen.getByRole('button', { name: '跳过并进入主界面' })
    fireEvent.click(skipBtn)

    expect(screen.getByText('MAIN_APP_READY')).toBeTruthy()
    expect(onOpenSettings).toHaveBeenCalledTimes(1)
  })

  it('桌面端遇到 401 登录页时仍提供跳过前往设置的出口，防止被锁死在登录页', async () => {
    mockApiGet.mockResolvedValue({
      data: { data: { auth_enabled: true, authenticated: false } },
    })
    const onOpenSettings = vi.fn()

    renderGate(onOpenSettings)

    const bypassBtn = await screen.findByRole('button', {
      name: '跳过并前往设置（切换服务端 / 离线模式）',
    })
    fireEvent.click(bypassBtn)

    await waitFor(() => {
      expect(screen.getByText('MAIN_APP_READY')).toBeTruthy()
      expect(onOpenSettings).toHaveBeenCalledTimes(1)
    })
  })
})
