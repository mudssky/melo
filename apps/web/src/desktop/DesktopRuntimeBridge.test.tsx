import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, render, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { usePlayerStore } from '../features/player/playerStore'
import type { DesktopTrayAction } from './bridge'
import { DesktopRuntimeBridge } from './DesktopRuntimeBridge'
import { useDesktopOfflineStore } from './offlineStore'

const mockSetDesktopBrowserAudioActive = vi.fn()
const mockApiPost = vi.fn().mockResolvedValue({ data: { data: {} } })
const mockUploadDesktopFilesToRemote = vi.fn()
let capturedTrayActionHandler: ((action: DesktopTrayAction) => void) | null =
  null
let capturedFilesDroppedHandler: ((paths: string[]) => void) | null = null

vi.mock('../api/client', () => ({
  buildSongArtworkUrl: (id: number) => `http://127.0.0.1:38123/art/${id}`,
  createApiClient: () => ({ POST: mockApiPost }),
  getApiBaseUrl: () => 'http://127.0.0.1:38123',
  getApiToken: () => 'remote-token',
  isTauriDesktop: () => true,
  setApiBaseUrl: vi.fn(),
  setApiToken: vi.fn(),
  unwrapApiData: <T,>(v: T) => v,
}))

vi.mock('../features/player/useSongLyrics', () => ({
  useSongLyrics: () => ({ data: null }),
  useRichSongLyrics: () => ({ data: null, timedLines: [] }),
}))

vi.mock('./bridge', () => ({
  checkDesktopUpdate: vi.fn().mockResolvedValue(null),
  dispatchDesktopMediaAction: vi.fn(),
  flushDesktopOfflinePlayEvents: vi.fn().mockResolvedValue(null),
  getDesktopDaemonBaseUrl: vi.fn().mockResolvedValue('http://127.0.0.1:38123'),
  getDesktopOfflineCacheSummary: vi.fn().mockResolvedValue(null),
  getDesktopPrefs: vi.fn().mockResolvedValue({
    close_to_tray: true,
    window_memory_policy: 'hide_to_tray',
    idle_destroy_minutes: 15,
    close_lyrics_on_webui_mode: false,
    connection_mode: 'local',
    active_profile_id: null,
    remote_profiles: [],
    main_bounds: null,
    mini_position: null,
    lyrics_position: null,
    lyrics_bounds: null,
  }),
  getDesktopWindowState: vi.fn().mockResolvedValue({
    mini_mode: false,
    mini_playlist_expanded: false,
    desktop_lyrics_open: false,
    desktop_lyrics_locked: false,
  }),
  refreshDesktopNativeAudioDevice: vi
    .fn()
    .mockResolvedValue({ status: null, devices: [] }),
  setDesktopBrowserAudioActive: (active: boolean) => {
    mockSetDesktopBrowserAudioActive(active)
    return Promise.resolve()
  },
  subscribeDesktopFilesDropped: vi.fn(
    async (handler: (paths: string[]) => void) => {
      capturedFilesDroppedHandler = handler
      return () => {
        capturedFilesDroppedHandler = null
      }
    },
  ),
  subscribeDesktopLyricsLock: vi.fn().mockResolvedValue(() => {}),
  subscribeDesktopLyricsState: vi.fn().mockResolvedValue(() => {}),
  subscribeDesktopMediaActions: vi.fn().mockResolvedValue(() => {}),
  subscribeDesktopTrayActions: vi.fn(
    async (handler: (action: DesktopTrayAction) => void) => {
      capturedTrayActionHandler = handler
      return () => {
        capturedTrayActionHandler = null
      }
    },
  ),
  subscribeDesktopWindowMode: vi.fn().mockResolvedValue(() => {}),
  syncDesktopLyricsOverlay: vi.fn().mockResolvedValue(undefined),
  syncDesktopMediaMetadata: vi.fn().mockResolvedValue(undefined),
  testDesktopRemoteConnection: vi.fn().mockResolvedValue(null),
  uploadDesktopFilesToRemote: (
    paths: string[],
    baseUrl: string,
    token: string,
  ) => mockUploadDesktopFilesToRemote(paths, baseUrl, token),
}))

describe('DesktopRuntimeBridge browser audio active guard', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    capturedTrayActionHandler = null
    capturedFilesDroppedHandler = null
    useDesktopOfflineStore.setState({
      connectionMode: 'local',
      activeProfileId: null,
      activeProfileName: null,
      offlineMode: false,
      desktopLyricsOpen: false,
    })
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      isPlaying: false,
      tracks: [],
      currentIndex: -1,
    })
  })

  afterEach(() => {
    cleanup()
  })

  it('根据 outputTarget === "browser" && isPlaying 动态上报活跃状态并响应降级提示事件', async () => {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const onNotify = vi.fn()

    const { unmount } = render(
      <QueryClientProvider client={qc}>
        <DesktopRuntimeBridge onNotify={onNotify} />
      </QueryClientProvider>,
    )

    // 初始 desktop-native + 未播放 => 上报 false
    await waitFor(() => {
      expect(mockSetDesktopBrowserAudioActive).toHaveBeenLastCalledWith(false)
    })

    // 切为浏览器 <audio> 且开始播放 => 上报 true
    act(() => {
      usePlayerStore.setState({ outputTarget: 'browser', isPlaying: true })
    })
    await waitFor(() => {
      expect(mockSetDesktopBrowserAudioActive).toHaveBeenLastCalledWith(true)
    })

    // 暂停浏览器播放 => 上报 false
    act(() => {
      usePlayerStore.setState({ isPlaying: false })
    })
    await waitFor(() => {
      expect(mockSetDesktopBrowserAudioActive).toHaveBeenLastCalledWith(false)
    })

    // 切回 desktop-native 并播放 => 仍为 false（Rust 原生引擎不受 WebView 销毁影响）
    act(() => {
      usePlayerStore.setState({
        outputTarget: 'desktop-native',
        isPlaying: true,
      })
    })
    await waitFor(() => {
      expect(mockSetDesktopBrowserAudioActive).toHaveBeenLastCalledWith(false)
    })

    // 收到 Rust 浏览器音频防断播降级通知事件时提示用户
    await waitFor(() => {
      expect(capturedTrayActionHandler).not.toBeNull()
    })
    act(() => {
      capturedTrayActionHandler?.('browser_audio_protected_hide')
    })
    expect(onNotify).toHaveBeenCalledWith(
      '当前正在使用浏览器音频播放，已自动降级为仅隐藏窗口以免中断播歌',
    )

    unmount()
    expect(mockSetDesktopBrowserAudioActive).toHaveBeenLastCalledWith(false)
  })

  it('远端模式拖放上传至服务端、离线阻断提示，本地模式保持 /api/open 流程', async () => {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const invalidateSpy = vi.spyOn(qc, 'invalidateQueries')
    const onNotify = vi.fn()
    mockUploadDesktopFilesToRemote.mockResolvedValue({
      uploaded_count: 2,
      skipped_count: 1,
      failed_count: 0,
      uploaded_song_ids: [10, 11],
      errors: [],
    })

    render(
      <QueryClientProvider client={qc}>
        <DesktopRuntimeBridge onNotify={onNotify} />
      </QueryClientProvider>,
    )

    await waitFor(() => {
      expect(capturedFilesDroppedHandler).not.toBeNull()
    })

    // 1. 本地模式：继续走 /api/open
    act(() => {
      capturedFilesDroppedHandler?.(['/music/local.flac'])
    })
    await waitFor(() => {
      expect(mockApiPost).toHaveBeenCalledWith('/api/open', {
        body: { target: '/music/local.flac', mode: 'cli' },
      })
    })
    expect(mockUploadDesktopFilesToRemote).not.toHaveBeenCalled()

    // 2. 远端模式离线：提示恢复联网后可拖放上传，不触发上传
    act(() => {
      useDesktopOfflineStore.setState({
        connectionMode: 'remote',
        offlineMode: true,
      })
      capturedFilesDroppedHandler?.(['/music/album'])
    })
    expect(onNotify).toHaveBeenCalledWith(
      '当前处于离线模式，恢复联网后可拖放上传到远端曲库',
    )
    expect(mockUploadDesktopFilesToRemote).not.toHaveBeenCalled()

    // 3. 远端模式在线：调用 uploadDesktopFilesToRemote 并刷新曲库查询
    act(() => {
      useDesktopOfflineStore.setState({
        connectionMode: 'remote',
        offlineMode: false,
      })
      capturedFilesDroppedHandler?.(['/music/album'])
    })
    await waitFor(() => {
      expect(mockUploadDesktopFilesToRemote).toHaveBeenCalledWith(
        ['/music/album'],
        'http://127.0.0.1:38123',
        'remote-token',
      )
    })
    await waitFor(() => {
      expect(onNotify).toHaveBeenCalledWith('已上传 2 首到远端曲库，跳过 1 项')
    })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['songs'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['library'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['library-songs'] })
  })
})
