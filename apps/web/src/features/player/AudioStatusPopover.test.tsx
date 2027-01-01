import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AudioStatusPopover } from './AudioStatusPopover'
import { usePlayerStore } from './playerStore'

const mockState = vi.hoisted(() => ({ desktop: true }))

vi.mock('../../api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../api/client')>()
  return {
    ...actual,
    isTauriDesktop: () => mockState.desktop,
    fetchSystemStreamCapabilities: vi.fn().mockResolvedValue(null),
    probeSongStreamSignal: vi.fn().mockResolvedValue(null),
  }
})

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
    mockState.desktop = true
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      streamQuality: 'original',
      tracks: [],
      currentIndex: -1,
    })
  })

  afterEach(() => {
    cleanup()
  })

  it('Tauri 桌面端处于默认 desktop-native 时隐藏非常规出声通道按钮，仅展示原生声卡规格与音质', () => {
    renderPopover()
    expect(screen.getByText('本机原生引擎独占直出')).toBeTruthy()
    expect(screen.getByText('Studio DAC')).toBeTruthy()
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
})
