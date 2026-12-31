import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as downloadApi from '../downloads/downloadApi'
import { ExternalToolsCard } from './ExternalToolsCard'

vi.mock('../downloads/downloadApi', async (importOriginal) => {
  const actual = await importOriginal<typeof downloadApi>()
  return {
    ...actual,
    fetchSystemTools: vi.fn(),
    updateManagedFfmpeg: vi.fn(),
    removeManagedFfmpeg: vi.fn(),
    updateManagedYtdlp: vi.fn(),
    removeManagedYtdlp: vi.fn(),
  }
})

function renderCard(onNotify = vi.fn()) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ExternalToolsCard onNotify={onNotify} />
    </QueryClientProvider>,
  )
}

describe('ExternalToolsCard', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('offers one-click managed install for missing ffmpeg and triggers update API', async () => {
    vi.mocked(downloadApi.fetchSystemTools).mockResolvedValue({
      ffmpeg: {
        name: 'ffmpeg',
        available: false,
        source: 'missing',
        path: null,
        version: null,
        managed_path: '/data/melo/tools/ffmpeg',
        managed_installed: false,
        can_manage_update: true,
        install_hint: '可一键安装托管版 ffmpeg',
      },
      ytdlp: {
        name: 'yt-dlp',
        available: true,
        source: 'system_path',
        path: '/opt/homebrew/bin/yt-dlp',
        version: '2026.10.26',
        managed_path: '/data/melo/tools/yt-dlp',
        managed_installed: false,
        can_manage_update: true,
        install_hint: null,
      },
    })
    vi.mocked(downloadApi.updateManagedFfmpeg).mockResolvedValue({
      version: 'ffmpeg version 6.1.1',
      path: '/data/melo/tools/ffmpeg',
      source: 'managed',
      sha256: 'abc123',
    })

    const onNotify = vi.fn()
    renderCard(onNotify)

    const buttons = await screen.findAllByRole('button', {
      name: '安装/切到托管最新版',
    })
    expect(buttons).toHaveLength(2)

    fireEvent.click(buttons[0])

    await waitFor(() => {
      expect(downloadApi.updateManagedFfmpeg).toHaveBeenCalledTimes(1)
    })
    expect(onNotify).toHaveBeenCalledWith(
      expect.stringContaining('ffmpeg version 6.1.1'),
    )
  })

  it('allows switching managed ffmpeg back to system PATH', async () => {
    vi.mocked(downloadApi.fetchSystemTools).mockResolvedValue({
      ffmpeg: {
        name: 'ffmpeg',
        available: true,
        source: 'managed',
        path: '/data/melo/tools/ffmpeg',
        version: 'ffmpeg version 6.1.1',
        managed_path: '/data/melo/tools/ffmpeg',
        managed_installed: true,
        can_manage_update: true,
        install_hint: null,
      },
      ytdlp: {
        name: 'yt-dlp',
        available: true,
        source: 'system_path',
        path: '/opt/homebrew/bin/yt-dlp',
        version: '2026.10.26',
        managed_path: '/data/melo/tools/yt-dlp',
        managed_installed: false,
        can_manage_update: true,
        install_hint: null,
      },
    })
    vi.mocked(downloadApi.removeManagedFfmpeg).mockResolvedValue({
      ffmpeg: {
        name: 'ffmpeg',
        available: false,
        source: 'missing',
        path: null,
        version: null,
        managed_path: '/data/melo/tools/ffmpeg',
        managed_installed: false,
        can_manage_update: true,
        install_hint: null,
      },
      ytdlp: {
        name: 'yt-dlp',
        available: true,
        source: 'system_path',
        path: '/opt/homebrew/bin/yt-dlp',
        version: '2026.10.26',
        managed_path: '/data/melo/tools/yt-dlp',
        managed_installed: false,
        can_manage_update: true,
        install_hint: null,
      },
    })

    const onNotify = vi.fn()
    renderCard(onNotify)

    const removeBtn = await screen.findByRole('button', { name: '切回系统版' })
    fireEvent.click(removeBtn)

    await waitFor(() => {
      expect(downloadApi.removeManagedFfmpeg).toHaveBeenCalledTimes(1)
    })
    expect(onNotify).toHaveBeenCalledWith(
      expect.stringContaining('已移除托管版 ffmpeg'),
    )
  })
})
