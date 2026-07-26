import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactElement, ReactNode } from 'react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { LibrarySongPage, LibraryStatsResponse } from '@/api/library'
import { EmptyState } from '@/components/EmptyState'
import {
  SEARCH_DEBOUNCE_MS,
  SEARCH_HISTORY_KEY,
  SearchField,
} from '@/components/SearchField'
import { formatDuration, TrackRow } from '@/components/TrackRow'
import {
  AlbumsPage,
  ArtistsPage,
  LibraryLayout,
  SearchPage,
  SongsPage,
} from '@/features/library'

/**
 * 构造测试用 QueryClient（禁用重试）。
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
 * 渲染带 Router + Query 的 library 路由树。
 *
 * @param initialPath 初始路径
 * @returns Testing Library 结果
 */
function renderLibrary(initialPath: string) {
  const client = createTestClient()

  function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={[initialPath]}>{children}</MemoryRouter>
      </QueryClientProvider>
    )
  }

  return render(
    <Routes>
      <Route path="/library" element={<LibraryLayout />}>
        <Route path="songs" element={<SongsPage />} />
        <Route path="artists" element={<ArtistsPage />} />
        <Route path="albums" element={<AlbumsPage />} />
        <Route path="search" element={<SearchPage />} />
      </Route>
    </Routes>,
    { wrapper: Wrapper },
  )
}

/**
 * 渲染任意带 Query 的节点。
 *
 * @param ui 节点
 * @returns 渲染结果
 */
function renderWithQuery(ui: ReactElement) {
  const client = createTestClient()
  return render(ui, {
    wrapper: ({ children }) => (
      <QueryClientProvider client={client}>{children}</QueryClientProvider>
    ),
  })
}

/** 样例歌曲分页。 */
const sampleSongsPage: LibrarySongPage = {
  items: [
    { id: 1, title: 'Blue Bird', lyrics_source_kind: 'none' },
    { id: 2, title: 'Again', lyrics_source_kind: 'embedded' },
  ],
  total: 2,
  limit: 50,
  offset: 0,
}

/** 样例统计。 */
const sampleStats: LibraryStatsResponse = {
  songs: 2,
  artists: 1,
  albums: 1,
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  localStorage.clear()
})

describe('formatDuration', () => {
  it('格式化秒数为 m:ss', () => {
    expect(formatDuration(125)).toBe('2:05')
    expect(formatDuration(null)).toBe('—')
  })
})

describe('TrackRow', () => {
  it('主区域播放、+ 仅加入队列', async () => {
    const user = userEvent.setup()
    const onPlay = vi.fn()
    const onAdd = vi.fn()

    renderWithQuery(
      <TrackRow
        track={{
          id: 7,
          title: 'Sparkle',
          artist: 'RADWIMPS',
          durationSeconds: 537,
        }}
        onPlay={onPlay}
        onAddToQueue={onAdd}
      />,
    )

    expect(screen.getByText('Sparkle')).toBeInTheDocument()
    expect(screen.getByText('RADWIMPS')).toBeInTheDocument()
    expect(screen.getByText('8:57')).toBeInTheDocument()

    await user.click(screen.getByTestId('track-main'))
    expect(onPlay).toHaveBeenCalledWith(
      expect.objectContaining({ id: 7, title: 'Sparkle' }),
    )
    expect(onAdd).not.toHaveBeenCalled()

    await user.click(screen.getByTestId('track-add-queue'))
    expect(onAdd).toHaveBeenCalledWith(
      expect.objectContaining({ id: 7, title: 'Sparkle' }),
    )
  })
})

describe('EmptyState', () => {
  it('渲染空态文案', () => {
    render(
      <EmptyState
        title="媒体库还是空的"
        description="先扫描"
        hint="melo library scan"
      />,
    )
    expect(screen.getByTestId('empty-state')).toBeInTheDocument()
    expect(screen.getByText('媒体库还是空的')).toBeInTheDocument()
    expect(screen.getByText('melo library scan')).toBeInTheDocument()
  })
})

describe('SearchField', () => {
  it('debounce 后调用 onSearch', async () => {
    const onSearch = vi.fn()
    const user = userEvent.setup()

    render(
      <SearchField
        onSearch={onSearch}
        showHistory={false}
        debounceMs={SEARCH_DEBOUNCE_MS}
      />,
    )

    // 首次 mount 会以空串触发一次
    await waitFor(() => {
      expect(onSearch).toHaveBeenCalled()
    })
    onSearch.mockClear()

    await user.type(screen.getByTestId('search-input'), 'yoru')

    await waitFor(
      () => {
        expect(onSearch).toHaveBeenCalledWith('yoru')
      },
      { timeout: 1500 },
    )
  })

  it('回车写入最近搜索历史', async () => {
    const onSearch = vi.fn()
    const user = userEvent.setup()

    render(<SearchField onSearch={onSearch} />)

    const input = screen.getByTestId('search-input')
    await user.clear(input)
    await user.type(input, 'blue{Enter}')

    expect(onSearch).toHaveBeenCalledWith('blue')
    expect(
      JSON.parse(localStorage.getItem(SEARCH_HISTORY_KEY) ?? '[]'),
    ).toEqual(['blue'])
  })
})

describe('Library pages', () => {
  beforeEach(() => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/library/stats')) {
          return {
            ok: true,
            json: async () => ({ code: 0, msg: 'ok', data: sampleStats }),
          }
        }
        if (url.includes('/api/library/songs')) {
          return {
            ok: true,
            json: async () => ({ code: 0, msg: 'ok', data: sampleSongsPage }),
          }
        }
        if (url.includes('/api/library/artists')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: [{ id: 1, name: 'LiSA' }],
            }),
          }
        }
        if (url.includes('/api/library/albums')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: [{ id: 1, title: 'LANDSPACE', year: 2012 }],
            }),
          }
        }
        if (url.includes('/api/library/search')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: {
                items: [
                  { id: 1, title: 'Blue Bird', lyrics_source_kind: 'none' },
                ],
                total: 1,
                limit: 50,
                offset: 0,
              } satisfies LibrarySongPage,
            }),
          }
        }
        if (url.includes('/api/playlists')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: [{ name: 'Favorites', kind: 'static', count: 0 }],
            }),
          }
        }
        return {
          ok: false,
          status: 404,
          json: async () => ({ code: 404, msg: 'not found' }),
        }
      }),
    )
  })

  it('渲染歌曲列表', async () => {
    renderLibrary('/library/songs')

    await waitFor(() => {
      expect(screen.getByText('Blue Bird')).toBeInTheDocument()
    })
    expect(screen.getByText('Again')).toBeInTheDocument()
    expect(screen.getByTestId('virtual-list')).toBeInTheDocument()
    expect(screen.getByTestId('library-stats')).toHaveTextContent('2 首')
  })

  it('空库显示空态', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/library/stats')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: { songs: 0, artists: 0, albums: 0 },
            }),
          }
        }
        if (url.includes('/api/library/songs')) {
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: { items: [], total: 0, limit: 50, offset: 0 },
            }),
          }
        }
        return {
          ok: true,
          json: async () => ({ code: 0, msg: 'ok', data: [] }),
        }
      }),
    )

    renderLibrary('/library/songs')

    await waitFor(() => {
      expect(screen.getByTestId('empty-state')).toBeInTheDocument()
    })
    expect(screen.getByText(/媒体库还是空的/)).toBeInTheDocument()
  })

  it('搜索会请求 /api/library/search', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.includes('/api/library/stats')) {
        return {
          ok: true,
          json: async () => ({ code: 0, msg: 'ok', data: sampleStats }),
        }
      }
      if (url.includes('/api/library/search')) {
        return {
          ok: true,
          json: async () => ({
            code: 0,
            msg: 'ok',
            data: {
              items: [
                { id: 1, title: 'Blue Bird', lyrics_source_kind: 'none' },
              ],
              total: 1,
              limit: 50,
              offset: 0,
            },
          }),
        }
      }
      return {
        ok: true,
        json: async () => ({ code: 0, msg: 'ok', data: sampleSongsPage }),
      }
    })
    vi.stubGlobal('fetch', fetchMock)

    renderLibrary('/library/search?q=blue')

    await waitFor(() => {
      expect(screen.getByText('Blue Bird')).toBeInTheDocument()
    })

    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining('/api/library/search?query=blue'),
      expect.anything(),
    )
  })

  it('艺术家列表渲染', async () => {
    renderLibrary('/library/artists')
    await waitFor(() => {
      expect(screen.getByTestId('artists-list')).toBeInTheDocument()
    })
    expect(
      within(screen.getByTestId('artists-list')).getByText('LiSA'),
    ).toBeInTheDocument()
  })
})
