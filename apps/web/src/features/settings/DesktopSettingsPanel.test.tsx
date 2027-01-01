import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  DesktopPrefs,
  DesktopWindowMemoryPolicy,
} from '../../desktop/bridge'
import { usePlayerStore } from '../player/playerStore'
import { DesktopSettingsPanel } from './DesktopSettingsPanel'

const mockGetDesktopPrefs = vi.fn<() => Promise<DesktopPrefs | null>>()
const mockGetDesktopDaemonStatus = vi.fn()
const mockSetDesktopCloseToTray = vi.fn()
const mockSetDesktopWindowMemoryPolicy = vi.fn()
const mockOpenDesktopWebuiInBrowser = vi.fn()
const mockEnterDesktopWebuiTrayMode = vi.fn()
const mockRestoreDesktopWindow = vi.fn()

vi.mock('../../api/client', () => ({
  isTauriDesktop: () => true,
}))

vi.mock('../../desktop/bridge', () => ({
  checkDesktopUpdate: vi.fn().mockResolvedValue(null),
  enterDesktopWebuiTrayMode: (...args: unknown[]) =>
    mockEnterDesktopWebuiTrayMode(...args),
  getDesktopDaemonStatus: () => mockGetDesktopDaemonStatus(),
  getDesktopPrefs: () => mockGetDesktopPrefs(),
  installDesktopUpdate: vi.fn().mockResolvedValue(false),
  openDesktopWebuiInBrowser: () => mockOpenDesktopWebuiInBrowser(),
  quitDesktopApp: vi.fn().mockResolvedValue(undefined),
  restoreDesktopWindow: () => mockRestoreDesktopWindow(),
  setDesktopCloseToTray: (...args: unknown[]) =>
    mockSetDesktopCloseToTray(...args),
  setDesktopWindowMemoryPolicy: (...args: unknown[]) =>
    mockSetDesktopWindowMemoryPolicy(...args),
}))

function createPrefs(overrides: Partial<DesktopPrefs> = {}): DesktopPrefs {
  return {
    close_to_tray: true,
    window_memory_policy: 'hide_to_tray',
    idle_destroy_minutes: 15,
    close_lyrics_on_webui_mode: false,
    connection_mode: 'local',
    auto_cache_mode: 'auto',
    active_profile_id: null,
    remote_profiles: [],
    main_bounds: null,
    mini_position: null,
    lyrics_position: null,
    lyrics_bounds: null,
    ...overrides,
  }
}

function renderPanel(onNotify = vi.fn()) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return {
    onNotify,
    ...render(
      <QueryClientProvider client={qc}>
        <DesktopSettingsPanel onNotify={onNotify} />
      </QueryClientProvider>,
    ),
  }
}

describe('DesktopSettingsPanel window & WebView memory policy', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGetDesktopDaemonStatus.mockResolvedValue({
      base_url: 'http://127.0.0.1:38123',
      running: true,
      owns_sidecar: true,
      port: 38123,
    })
    mockGetDesktopPrefs.mockResolvedValue(createPrefs())
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      isPlaying: false,
    })
  })

  afterEach(() => {
    cleanup()
  })

  it('支持切换 4 档窗口与内存治理策略、调整闲置释放时长并同步歌词窗开关', async () => {
    let currentPrefs = createPrefs()
    mockGetDesktopPrefs.mockImplementation(async () => currentPrefs)
    mockSetDesktopWindowMemoryPolicy.mockImplementation(
      async (
        policy: DesktopWindowMemoryPolicy,
        opts?: {
          idleDestroyMinutes?: number | null
          closeLyricsOnWebuiMode?: boolean | null
        },
      ) => {
        currentPrefs = createPrefs({
          ...currentPrefs,
          window_memory_policy: policy,
          idle_destroy_minutes:
            opts?.idleDestroyMinutes ?? currentPrefs.idle_destroy_minutes,
          close_lyrics_on_webui_mode:
            opts?.closeLyricsOnWebuiMode ??
            currentPrefs.close_lyrics_on_webui_mode,
        })
        return currentPrefs
      },
    )

    const { onNotify } = renderPanel()
    await screen.findByText('窗口与内存治理策略')

    // 切换到闲置自动释放 WebView
    fireEvent.click(screen.getByText('闲置自动释放 WebView'))
    await waitFor(() => {
      expect(mockSetDesktopWindowMemoryPolicy).toHaveBeenCalledWith(
        'idle_destroy_webview',
        { idleDestroyMinutes: 15, closeLyricsOnWebuiMode: false },
      )
    })

    // 出现 5/15/30/60 分钟预设按钮，选择 30 分钟
    const btn30 = await screen.findByRole('button', { name: '30 分钟' })
    fireEvent.click(btn30)
    await waitFor(() => {
      expect(mockSetDesktopWindowMemoryPolicy).toHaveBeenCalledWith(
        'idle_destroy_webview',
        { idleDestroyMinutes: 30, closeLyricsOnWebuiMode: false },
      )
    })

    // 开启「进入 WebUI 模式时同步关闭桌面歌词窗」
    const lyricsToggle = screen.getByRole('button', { name: '已关闭' })
    fireEvent.click(lyricsToggle)
    await waitFor(() => {
      expect(mockSetDesktopWindowMemoryPolicy).toHaveBeenCalledWith(
        'idle_destroy_webview',
        { idleDestroyMinutes: 30, closeLyricsOnWebuiMode: true },
      )
    })
    expect(onNotify).toHaveBeenCalled()
  })

  it('在浏览器 <audio> 出声模式下展示防断播保护提示，并支持快捷打开或切换 WebUI 模式', async () => {
    usePlayerStore.setState({ outputTarget: 'browser', isPlaying: true })
    mockOpenDesktopWebuiInBrowser.mockResolvedValue('http://127.0.0.1:38123')
    mockEnterDesktopWebuiTrayMode.mockResolvedValue(
      createPrefs({ window_memory_policy: 'webui_tray_only' }),
    )

    const { onNotify } = renderPanel()
    await screen.findByText('窗口与内存治理策略')

    expect(
      screen.getByText(/当前出声通道为「浏览器 <audio>」/),
    ).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '在浏览器打开 WebUI' }))
    await waitFor(() => {
      expect(mockOpenDesktopWebuiInBrowser).toHaveBeenCalledTimes(1)
      expect(onNotify).toHaveBeenCalledWith(
        '✓ 已在系统浏览器打开 WebUI（http://127.0.0.1:38123）',
      )
    })

    fireEvent.click(
      screen.getByRole('button', { name: '立即切换至纯 WebUI 省内存模式' }),
    )
    await waitFor(() => {
      expect(mockEnterDesktopWebuiTrayMode).toHaveBeenCalledWith(true)
      expect(onNotify).toHaveBeenCalledWith(
        '✓ 已切换至纯 WebUI 省内存模式并在浏览器打开 WebUI',
      )
    })
  })
})
