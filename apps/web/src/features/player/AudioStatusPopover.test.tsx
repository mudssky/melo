import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { AudioStatusPopover } from './AudioStatusPopover'
import { usePlayerStore } from './playerStore'

const mockState = vi.hoisted(() => ({ desktop: true }))
const mockListOfflineTracks = vi.hoisted(() => vi.fn())
const mockSetOfflinePinned = vi.hoisted(() => vi.fn())
const mockCacheOfflineTrack = vi.hoisted(() => vi.fn())

vi.mock('../../api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api/client')>()
  return {
    ...actual,
    isTauriDesktop: () => mockState.desktop,
    fetchSystemStreamCapabilities: vi.fn().mockResolvedValue(null),
    probeSongStreamSignal: vi.fn().mockResolvedValue(null),
  }
})

vi.mock('../../desktop/bridge', () => ({
  listDesktopOfflineTracks: (...args: unknown[]) =>
    mockListOfflineTracks(...args),
  setDesktopOfflinePinned: (...args: unknown[]) =>
    mockSetOfflinePinned(...args),
  cacheDesktopOfflineTrack: (...args: unknown[]) =>
    mockCacheOfflineTrack(...args),
}))

function renderPopover(onNotify = vi.fn()) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={qc}>
      <AudioStatusPopover
        open
        audioStatus={{
          configured_device: 'Studio DAC',
          active_device: 'Studio DAC',
          exclusive_mode: false,
          exclusive_active: false,
          source_spec: {
            sample_rate: 96000,
            channels: 2,
            bit_depth: 24,
            codec: 'flac',
            duration_seconds: 240,
          },
          output_sample_rate: 96000,
          output_channels: 2,
          resampled: false,
        }}
        onClose={vi.fn()}
        onToggleExclusive={vi.fn()}
        onOpenSettings={vi.fn()}
        onNotify={onNotify}
      />
    </QueryClientProvider>,
  )
}

describe('AudioStatusPopover 桌面防误触与三模式呈现', () => {
  beforeEach(() => {
    window.localStorage.clear()
    vi.clearAllMocks()
    mockState.desktop = true
    mockListOfflineTracks.mockResolvedValue([])
    mockSetOfflinePinned.mockResolvedValue(null)
    mockCacheOfflineTrack.mockResolvedValue(null)
    useDesktopOfflineStore.setState({
      connectionMode: 'local',
      activeProfileId: null,
      activeProfileName: null,
      offlineMode: false,
    })
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      nativePlayingFromCache: false,
      streamQuality: 'original',
      tracks: [],
      currentIndex: -1,
    })
  })

  afterEach(() => {
    cleanup()
  })

  it('Tauri 桌面端处于默认 desktop-native 且本地模式时隐藏非常规出声通道与流媒体音质', () => {
    renderPopover()
    expect(screen.getByText('音频输出状态')).toBeTruthy()
    expect(screen.getByText('本机原生引擎独占直出')).toBeTruthy()
    expect(screen.getByText('Studio DAC')).toBeTruthy()
    expect(screen.queryByText('流媒体音质')).toBeNull()
    expect(screen.queryByText('远端拉流音质')).toBeNull()
    expect(screen.queryByRole('button', { name: '浏览器播放' })).toBeNull()
    expect(screen.queryByRole('button', { name: '远端主机扬声器' })).toBeNull()
    expect(
      screen.queryByRole('button', { name: '恢复本机原生播放' }),
    ).toBeNull()
  })

  it('Tauri 桌面端处于非常规高级通道时展示提示徽章与一键恢复本机原生播放按钮', () => {
    usePlayerStore.setState({ outputTarget: 'remote-daemon' })
    const onNotify = vi.fn()
    renderPopover(onNotify)

    expect(screen.getByText(/高级通道：远端主机扬声器/)).toBeTruthy()
    const restoreBtn = screen.getByRole('button', { name: '恢复本机原生播放' })
    fireEvent.click(restoreBtn)

    expect(usePlayerStore.getState().outputTarget).toBe('desktop-native')
    expect(onNotify).toHaveBeenCalledWith('✓ 已恢复本机原生引擎播放')
  })

  it('Web 浏览器环境保留浏览器播放与远端主机扬声器常规双通道切换', () => {
    mockState.desktop = false
    usePlayerStore.setState({ outputTarget: 'browser' })
    renderPopover()

    expect(screen.getByRole('button', { name: '浏览器播放' })).toBeTruthy()
    const remoteBtn = screen.getByRole('button', { name: '远端主机扬声器' })
    fireEvent.click(remoteBtn)
    expect(usePlayerStore.getState().outputTarget).toBe('remote-daemon')
  })

  it('远端模式命中离线缓存时展示缓存命中徽章并支持一键固定离线（Pin）', async () => {
    useDesktopOfflineStore.setState({
      connectionMode: 'remote',
      activeProfileId: 'srv-nas',
      activeProfileName: '家庭 NAS',
      offlineMode: false,
    })
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      nativePlayingFromCache: true,
      tracks: [{ id: 10, title: '晴天', artist: '周杰伦' }],
      currentIndex: 0,
    })
    mockListOfflineTracks.mockResolvedValue([
      {
        cache_key: 'h10_original_orig',
        song_id: 10,
        audio_hash: 'h10',
        title: '晴天',
        artist: '周杰伦',
        album: '叶惠美',
        duration_seconds: 269,
        quality: 'original',
        format: 'original',
        audio_rel_path: 'audio/h10_original_orig.flac',
        audio_bytes: 25_000_000,
        artwork_rel_path: null,
        lyrics_rel_path: null,
        pinned: false,
        last_accessed_ms: 1000,
        cached_at_ms: 1000,
      },
    ])
    mockSetOfflinePinned.mockResolvedValue({
      cache_key: 'h10_original_orig',
      title: '晴天',
      pinned: true,
    })
    const onNotify = vi.fn()
    renderPopover(onNotify)

    await screen.findByText('离线缓存命中播放')
    await screen.findByText('原档无损')
    fireEvent.click(screen.getByRole('button', { name: '固定离线' }))

    await waitFor(() => {
      expect(mockSetOfflinePinned).toHaveBeenCalledWith(
        'srv-nas',
        'h10_original_orig',
        true,
      )
    })
  })
})
