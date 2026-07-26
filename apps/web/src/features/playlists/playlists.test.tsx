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
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { PlaylistDetail, PlaylistSummary } from '@/api/playlist'
import { nextQueueIndex, previousQueueIndex } from '@/api/queue'
import { QueueSheet } from '@/features/player/QueueSheet'
import {
  ConfirmationDialog,
  kindLabel,
  PlaylistDetailPage,
  PlaylistList,
  PlaylistsPage,
} from '@/features/playlists'
import { EMPTY_SNAPSHOT } from '@/stores/playbackStore'

/**
 * 构造测试用 QueryClient。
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
 * 包装 Query + Router。
 *
 * @param ui 节点
 * @param initialPath 初始路径
 * @returns 渲染结果
 */
function renderAt(ui: ReactElement, initialPath = '/playlists') {
  const client = createTestClient()

  function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={[initialPath]}>{children}</MemoryRouter>
      </QueryClientProvider>
    )
  }

  return render(ui, { wrapper: Wrapper })
}

/**
 * 渲染歌单路由树。
 *
 * @param initialPath 初始路径
 * @returns 渲染结果
 */
function renderPlaylists(initialPath = '/playlists') {
  return renderAt(
    <Routes>
      <Route path="/playlists" element={<PlaylistsPage />} />
      <Route path="/playlists/:id" element={<PlaylistDetailPage />} />
    </Routes>,
    initialPath,
  )
}

/**
 * 构造 envelope 成功响应。
 *
 * @param data 业务数据
 * @returns Response
 */
function okJson(data: unknown): Response {
  return new Response(JSON.stringify({ code: 0, msg: 'ok', data }), {
    status: 200,
    headers: { 'Content-Type': 'application/json' },
  })
}

/** 样例列表。 */
const sampleList: PlaylistSummary[] = [
  { name: 'Favorites', kind: 'static', count: 2, description: null },
  { name: 'Recent', kind: 'smart', count: 5, description: null },
]

/** 样例详情。 */
const sampleDetail: PlaylistDetail = {
  name: 'Favorites',
  kind: 'static',
  count: 2,
  description: '喜欢的歌',
  songs: [
    { id: 1, title: 'Blue Bird' },
    { id: 2, title: 'Again' },
  ],
}

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('kindLabel', () => {
  it('保留 kind 文字标签', () => {
    expect(kindLabel('static')).toBe('static')
    expect(kindLabel('smart')).toBe('smart')
    expect(kindLabel('ephemeral')).toBe('ephemeral')
  })
})

describe('queue reorder helpers', () => {
  it('计算上移下移边界', () => {
    expect(previousQueueIndex(0)).toBeNull()
    expect(previousQueueIndex(2)).toBe(1)
    expect(nextQueueIndex(2, 3)).toBeNull()
    expect(nextQueueIndex(1, 3)).toBe(2)
  })
})

describe('ConfirmationDialog', () => {
  it('危险确认分区并触发回调', async () => {
    const user = userEvent.setup()
    const onConfirm = vi.fn()
    const onCancel = vi.fn()

    render(
      <ConfirmationDialog
        open
        title="删除歌单"
        description="确定删除吗？"
        confirmLabel="删除"
        danger
        onConfirm={onConfirm}
        onCancel={onCancel}
      />,
    )

    expect(screen.getByTestId('confirmation-dialog')).toBeInTheDocument()
    await user.click(screen.getByTestId('confirmation-confirm'))
    expect(onConfirm).toHaveBeenCalledTimes(1)
    await user.click(screen.getByTestId('confirmation-cancel'))
    expect(onCancel).toHaveBeenCalledTimes(1)
  })
})

describe('PlaylistList', () => {
  it('渲染 chip 与删除按钮（仅 static）', async () => {
    const user = userEvent.setup()
    const onOpen = vi.fn()
    const onDelete = vi.fn()
    const onPlay = vi.fn()

    render(
      <PlaylistList
        items={sampleList}
        onOpen={onOpen}
        onDelete={onDelete}
        onPlay={onPlay}
      />,
    )

    expect(screen.getByText('static')).toBeInTheDocument()
    expect(screen.getByText('smart')).toBeInTheDocument()
    expect(screen.getByTestId('playlist-delete-Favorites')).toBeInTheDocument()
    expect(
      screen.queryByTestId('playlist-delete-Recent'),
    ).not.toBeInTheDocument()

    await user.click(screen.getByTestId('playlist-row-Favorites'))
    expect(onOpen).toHaveBeenCalledWith('Favorites')
  })
})

describe('PlaylistsPage', () => {
  it('加载列表并创建歌单', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(
      async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (
          url.endsWith('/api/playlists') &&
          (!init || init.method === 'GET')
        ) {
          return okJson(sampleList)
        }
        if (url.endsWith('/api/playlists') && init?.method === 'POST') {
          return okJson({ name: 'NewList', affected: 1 })
        }
        return new Response('not found', { status: 404 })
      },
    )
    vi.stubGlobal('fetch', fetchMock)

    renderPlaylists()

    await waitFor(() => {
      expect(screen.getByTestId('playlist-list')).toBeInTheDocument()
    })
    expect(screen.getByText('Favorites')).toBeInTheDocument()

    await user.click(screen.getByTestId('playlist-create-open'))
    await user.type(screen.getByTestId('playlist-form-name'), 'NewList')
    await user.click(screen.getByTestId('playlist-form-submit'))

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/playlists'),
        expect.objectContaining({ method: 'POST' }),
      )
    })
  })

  it('删除前弹出确认', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(
      async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (
          url.endsWith('/api/playlists') &&
          (!init || init.method === 'GET')
        ) {
          return okJson(sampleList)
        }
        if (
          url.includes('/api/playlists/Favorites') &&
          init?.method === 'DELETE'
        ) {
          return okJson({ name: 'Favorites' })
        }
        return new Response('not found', { status: 404 })
      },
    )
    vi.stubGlobal('fetch', fetchMock)

    renderPlaylists()
    await waitFor(() => {
      expect(
        screen.getByTestId('playlist-delete-Favorites'),
      ).toBeInTheDocument()
    })

    await user.click(screen.getByTestId('playlist-delete-Favorites'))
    expect(screen.getByTestId('confirmation-dialog')).toBeInTheDocument()
    await user.click(screen.getByTestId('confirmation-confirm'))

    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/playlists/Favorites'),
        expect.objectContaining({ method: 'DELETE' }),
      )
    })
  })
})

describe('PlaylistDetailPage', () => {
  it('展示详情并支持 load play', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(
      async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (url.includes('/api/playlists/Favorites') && url.includes('/load')) {
          return okJson({
            name: 'Favorites',
            mode: 'replace',
            count: 2,
            played: true,
          })
        }
        if (
          url.includes('/api/playlists/Favorites') &&
          (!init || init.method === 'GET') &&
          !url.includes('/load')
        ) {
          return okJson(sampleDetail)
        }
        return new Response('not found', { status: 404 })
      },
    )
    vi.stubGlobal('fetch', fetchMock)

    renderPlaylists('/playlists/Favorites')

    await waitFor(() => {
      expect(screen.getByTestId('playlist-detail-title')).toHaveTextContent(
        'Favorites',
      )
    })
    expect(screen.getByText('Blue Bird')).toBeInTheDocument()

    await user.click(screen.getByTestId('playlist-load-play'))
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringMatching(/\/api\/playlists\/Favorites\/load\?.*play=true/),
        expect.objectContaining({ method: 'POST' }),
      )
    })
  })
})

describe('QueueSheet', () => {
  it('高亮当前曲并支持 remove / move / clear 确认', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.fn(
      async (input: RequestInfo | URL, _init?: RequestInit) => {
        const url = String(input)
        if (url.includes('/api/queue/')) {
          return okJson({
            ...EMPTY_SNAPSHOT,
            queue_len: 2,
            queue_preview: ['A', 'C'],
            queue_index: 0,
            version: 2,
          })
        }
        return new Response('not found', { status: 404 })
      },
    )
    vi.stubGlobal('fetch', fetchMock)

    render(
      <QueueSheet
        open
        items={['A', 'B', 'C']}
        currentIndex={1}
        onClose={() => undefined}
      />,
    )

    const active = screen.getByTestId('queue-item-1')
    expect(active).toHaveAttribute('aria-current', 'true')
    expect(within(active).getByText('B')).toBeInTheDocument()

    await user.click(screen.getByTestId('queue-remove-1'))
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/queue/remove'),
        expect.objectContaining({ method: 'POST' }),
      )
    })

    await user.click(screen.getByTestId('queue-move-up-1'))
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/queue/move'),
        expect.objectContaining({ method: 'POST' }),
      )
    })

    await user.click(screen.getByTestId('queue-clear'))
    expect(screen.getByTestId('queue-clear-confirm')).toBeInTheDocument()
    await user.click(screen.getByTestId('queue-clear-confirm-yes'))
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        expect.stringContaining('/api/queue/clear'),
        expect.objectContaining({ method: 'POST' }),
      )
    })
  })
})
