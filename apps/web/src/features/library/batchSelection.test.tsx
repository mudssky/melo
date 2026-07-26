import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { LibrarySongPage, LibraryStatsResponse } from '@/api/library'
import { TrackRow } from '@/components/TrackRow'
import { LibraryLayout, SongsPage } from '@/features/library'
import {
  BATCH_SONG_LIMIT,
  clampBatchSongIds,
  formatBatchResultMessage,
  selectAllSongIds,
  toggleSongSelection,
} from '@/features/library/batchSelection'

/**
 * 构造测试 QueryClient。
 *
 * @returns QueryClient
 */
function createTestClient() {
  return new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })
}

/**
 * 渲染 Library Songs 路由。
 *
 * @returns 渲染结果
 */
function renderSongs() {
  const client = createTestClient()

  function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={['/library/songs']}>
          {children}
        </MemoryRouter>
      </QueryClientProvider>
    )
  }

  return render(
    <Routes>
      <Route path="/library" element={<LibraryLayout />}>
        <Route path="songs" element={<SongsPage />} />
      </Route>
    </Routes>,
    { wrapper: Wrapper },
  )
}

const sampleSongsPage: LibrarySongPage = {
  items: [
    { id: 1, title: 'Blue Bird', lyrics_source_kind: 'none' },
    { id: 2, title: 'Again', lyrics_source_kind: 'embedded' },
  ],
  total: 2,
  limit: 50,
  offset: 0,
}

const sampleStats: LibraryStatsResponse = {
  songs: 2,
  artists: 1,
  albums: 1,
}

/**
 * 构造通用 library fetch mock。
 *
 * @returns mock 函数
 */
function createLibraryFetchMock() {
  return vi.fn(async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url.includes('/api/library/stats')) {
      return {
        ok: true,
        json: async () => ({ code: 0, msg: 'ok', data: sampleStats }),
      }
    }
    if (/\/api\/library\/songs\/\d+/.test(url)) {
      const id = Number(url.match(/songs\/(\d+)/)?.[1] ?? 0)
      return {
        ok: true,
        json: async () => ({
          code: 0,
          msg: 'ok',
          data: {
            id,
            title: id === 2 ? 'Again' : 'Blue Bird',
            path: `/music/${id}.mp3`,
            duration_seconds: 100,
            lyrics_source_kind: 'none',
          },
        }),
      }
    }
    if (url.includes('/api/library/songs')) {
      return {
        ok: true,
        json: async () => ({ code: 0, msg: 'ok', data: sampleSongsPage }),
      }
    }
    if (url.includes('/api/playlists') && url.includes('/add')) {
      return {
        ok: true,
        json: async () => ({
          code: 0,
          msg: 'ok',
          data: { name: 'Favorites', affected: 2 },
        }),
      }
    }
    if (url.includes('/api/playlists')) {
      return {
        ok: true,
        json: async () => ({
          code: 0,
          msg: 'ok',
          data: [
            { name: 'Favorites', kind: 'static', count: 0 },
            { name: 'SmartHits', kind: 'smart', count: 3 },
          ],
        }),
      }
    }
    if (url.includes('/api/queue/add')) {
      return {
        ok: true,
        json: async () => ({
          code: 0,
          msg: 'ok',
          data: {
            backend_name: 'test',
            playback_state: 'stopped',
            queue_len: 2,
            queue_index: null,
            current_song: null,
            position_seconds: 0,
            volume_percent: 80,
            muted: false,
            repeat_mode: 'off',
            shuffle_enabled: false,
            has_next: false,
            has_prev: false,
            queue_preview: [],
            version: 1,
          },
        }),
      }
    }
    return {
      ok: false,
      status: 404,
      json: async () => ({ code: 404, msg: `not found ${url}` }),
    }
  })
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('batchSelection helpers', () => {
  it('toggle / selectAll / clamp', () => {
    const once = toggleSongSelection(new Set(), 1)
    expect([...once]).toEqual([1])
    expect(toggleSongSelection(once, 1).size).toBe(0)
    expect([...selectAllSongIds([3, 4])]).toEqual([3, 4])
    const clamped = clampBatchSongIds(
      Array.from({ length: BATCH_SONG_LIMIT + 5 }, (_, i) => i + 1),
    )
    expect(clamped.truncated).toBe(true)
    expect(clamped.ids).toHaveLength(BATCH_SONG_LIMIT)
  })

  it('formatBatchResultMessage', () => {
    expect(formatBatchResultMessage(2, 0)).toContain('成功 2')
    expect(formatBatchResultMessage(1, 1, 'boom')).toContain('失败 1')
    expect(formatBatchResultMessage(1, 0, undefined, true)).toContain('截断')
  })
})

describe('TrackRow selection', () => {
  it('勾选不触发 onPlay', async () => {
    const user = userEvent.setup()
    const onPlay = vi.fn()
    const onToggle = vi.fn()
    const client = createTestClient()

    render(
      <QueryClientProvider client={client}>
        <TrackRow
          track={{ id: 7, title: 'Sparkle', artist: 'RADWIMPS' }}
          selectable
          selected={false}
          onToggleSelect={onToggle}
          onPlay={onPlay}
        />
      </QueryClientProvider>,
    )

    await user.click(screen.getByTestId('track-select'))
    expect(onToggle).toHaveBeenCalledWith(
      expect.objectContaining({ id: 7, title: 'Sparkle' }),
    )
    expect(onPlay).not.toHaveBeenCalled()
  })
})

describe('SongsPage batch ops', () => {
  beforeEach(() => {
    vi.stubGlobal('fetch', createLibraryFetchMock())
  })

  it('空选禁用；多选入队与入静态歌单', async () => {
    const user = userEvent.setup()
    const fetchMock = createLibraryFetchMock()
    vi.stubGlobal('fetch', fetchMock)

    renderSongs()

    await waitFor(() => {
      expect(screen.getByText('Blue Bird')).toBeInTheDocument()
    })

    expect(screen.getByTestId('batch-add-queue')).toBeDisabled()
    expect(screen.getByTestId('batch-add-playlist')).toBeDisabled()

    const checkboxes = screen.getAllByTestId('track-select')
    await user.click(checkboxes[0]!)
    await user.click(checkboxes[1]!)

    await waitFor(() => {
      expect(screen.getByTestId('batch-selected-count')).toHaveTextContent(
        '已选 2 首',
      )
    })
    expect(screen.getByTestId('batch-add-queue')).not.toBeDisabled()

    await user.click(screen.getByTestId('batch-add-queue'))

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/queue/add'),
        expect.objectContaining({ method: 'POST' }),
      )
    })

    expect(
      fetchMock.mock.calls.some(([u]) =>
        String(u).includes('/api/player/play'),
      ),
    ).toBe(false)

    const select = screen.getByTestId('batch-playlist-select')
    expect(select.textContent).toContain('Favorites')
    expect(select.textContent).not.toContain('SmartHits')

    await user.click(screen.getByTestId('batch-select-all'))
    await user.selectOptions(select, 'Favorites')
    await waitFor(() => {
      expect(screen.getByTestId('batch-add-playlist')).not.toBeDisabled()
    })
    await user.click(screen.getByTestId('batch-add-playlist'))

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/playlists/Favorites/add'),
        expect.objectContaining({ method: 'POST' }),
      )
    })
  })
})
