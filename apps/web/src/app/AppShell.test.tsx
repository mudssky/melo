import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactElement, ReactNode } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { PlayerSnapshot } from '@/api/types'
import { AppShell } from '@/app/AppShell'
import { I18nProvider } from '@/i18n'
import { EMPTY_SNAPSHOT, usePlaybackStore } from '@/stores/playbackStore'

/**
 * 构造测试用播放快照。
 *
 * @param overrides 覆盖字段
 * @returns 完整快照
 */
function makeSnapshot(overrides: Partial<PlayerSnapshot> = {}): PlayerSnapshot {
  return {
    ...EMPTY_SNAPSHOT,
    backend_name: 'test',
    current_song: {
      song_id: 1,
      title: '测试曲目',
      duration_seconds: 200,
    },
    has_next: true,
    has_prev: true,
    playback_state: 'paused',
    position_seconds: 30,
    position_fraction: 0.15,
    queue_index: 0,
    queue_len: 2,
    queue_preview: ['测试曲目', '下一首'],
    version: 1,
    volume_percent: 80,
    ...overrides,
  }
}

/**
 * 健康检查成功响应。
 *
 * @returns fetch Response 形态
 */
function healthOkResponse() {
  return {
    ok: true,
    status: 200,
    headers: new Headers({ 'content-type': 'application/json' }),
    json: async () => ({
      code: 0,
      msg: 'ok',
      data: { status: 'ok', instance_id: 'test-instance' },
    }),
  }
}

/**
 * 播放器 status 成功响应。
 *
 * @param snapshot 快照
 * @returns fetch Response 形态
 */
function playerStatusResponse(snapshot: PlayerSnapshot) {
  return {
    ok: true,
    status: 200,
    headers: new Headers({ 'content-type': 'application/json' }),
    json: async () => ({
      code: 0,
      msg: 'ok',
      data: snapshot,
    }),
  }
}

/**
 * 测试包装：Query + Router。
 *
 * @param props 子节点
 * @returns 包装节点
 */
function TestProviders({ children }: { children: ReactNode }) {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        retry: false,
      },
    },
  })

  return (
    <QueryClientProvider client={client}>
      <I18nProvider initialLocale="zh-CN">
        <MemoryRouter initialEntries={['/library']}>{children}</MemoryRouter>
      </I18nProvider>
    </QueryClientProvider>
  )
}

/**
 * 渲染带上下文的组件。
 *
 * @param ui 节点
 * @returns RTL 结果
 */
function renderWithProviders(ui: ReactElement) {
  return render(ui, { wrapper: TestProviders })
}

/**
 * 取当前唯一的 player-bar 容器。
 *
 * @returns player-bar 元素
 */
function getPlayerBar() {
  return screen.getByTestId('player-bar')
}

/** 最小 mock WebSocket，避免真实连接。 */
class MockWebSocket {
  static CONNECTING = 0
  static OPEN = 1
  static CLOSING = 2
  static CLOSED = 3

  readyState = MockWebSocket.CONNECTING
  url: string

  private listeners = new Map<string, Set<(event: Event) => void>>()

  /**
   * @param url 连接地址
   */
  constructor(url: string) {
    this.url = url
    MockWebSocket.instances.push(this)
  }

  static instances: MockWebSocket[] = []

  /**
   * 注册事件监听。
   *
   * @param type 事件名
   * @param listener 回调
   * @returns 无
   */
  addEventListener(type: string, listener: (event: Event) => void): void {
    const set = this.listeners.get(type) ?? new Set()
    set.add(listener)
    this.listeners.set(type, set)
  }

  /**
   * 移除事件监听。
   *
   * @param type 事件名
   * @param listener 回调
   * @returns 无
   */
  removeEventListener(type: string, listener: (event: Event) => void): void {
    this.listeners.get(type)?.delete(listener)
  }

  /**
   * 触发事件。
   *
   * @param type 事件名
   * @param event 事件对象
   * @returns 无
   */
  dispatch(type: string, event: Event): void {
    this.listeners.get(type)?.forEach((listener) => {
      listener(event)
    })
  }

  /**
   * 模拟 open。
   *
   * @returns 无
   */
  open(): void {
    this.readyState = MockWebSocket.OPEN
    this.dispatch('open', new Event('open'))
  }

  /**
   * 模拟 close。
   *
   * @returns 无
   */
  close(): void {
    if (this.readyState === MockWebSocket.CLOSED) {
      return
    }
    this.readyState = MockWebSocket.CLOSED
    this.dispatch('close', new CloseEvent('close'))
  }

  /**
   * 发送（测试未用）。
   *
   * @returns 无
   */
  send(): void {
    // no-op
  }
}

describe('AppShell + PlayerBar', () => {
  beforeEach(() => {
    usePlaybackStore.getState().reset()
    MockWebSocket.instances = []
    vi.stubGlobal('WebSocket', MockWebSocket as unknown as typeof WebSocket)
  })

  afterEach(() => {
    cleanup()
    // 关闭残留 mock socket，阻止重连定时器再创建实例
    for (const socket of MockWebSocket.instances) {
      socket.close()
    }
    MockWebSocket.instances = []
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
    vi.clearAllTimers()
  })

  it('渲染壳布局与 PlayerBar', async () => {
    const snapshot = makeSnapshot()
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/system/health')) {
          return healthOkResponse()
        }
        if (url.includes('/api/player/status')) {
          return playerStatusResponse(snapshot)
        }
        return { ok: false, status: 404, json: async () => ({}) }
      }),
    )

    renderWithProviders(
      <AppShell>
        <div>主内容占位</div>
      </AppShell>,
    )

    expect(screen.getByTestId('app-shell')).toBeInTheDocument()
    expect(screen.getByText('Melo')).toBeInTheDocument()
    expect(screen.getByText('Library')).toBeInTheDocument()
    expect(screen.getByText('主内容占位')).toBeInTheDocument()
    expect(getPlayerBar()).toBeInTheDocument()

    await waitFor(() => {
      expect(within(getPlayerBar()).getByText('测试曲目')).toBeInTheDocument()
    })
  })

  it('播放/暂停 aria-label 随状态切换', async () => {
    // 该用例验证 remote 模式下 UI 跟随权威快照
    usePlaybackStore.getState().setMode('remote')
    const snapshot = makeSnapshot({ playback_state: 'paused' })
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/system/health')) {
          return healthOkResponse()
        }
        if (url.includes('/api/player/status')) {
          return playerStatusResponse(snapshot)
        }
        return { ok: false, status: 404, json: async () => ({}) }
      }),
    )

    renderWithProviders(
      <AppShell>
        <div>主内容</div>
      </AppShell>,
    )

    await waitFor(() => {
      expect(
        within(getPlayerBar()).getByTestId('play-pause-button'),
      ).toHaveAttribute('aria-label', '播放')
    })

    usePlaybackStore
      .getState()
      .applySnapshot(makeSnapshot({ playback_state: 'playing' }))

    await waitFor(() => {
      expect(
        within(getPlayerBar()).getByTestId('play-pause-button'),
      ).toHaveAttribute('aria-label', '暂停')
    })
  })

  it('seek 松手后调用 POST /api/player/seek', async () => {
    usePlaybackStore.getState().setMode('remote')
    const snapshot = makeSnapshot({
      position_seconds: 10,
      current_song: {
        song_id: 1,
        title: 'Seek 曲',
        duration_seconds: 100,
      },
    })

    const fetchMock = vi.fn(
      async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (url.includes('/api/system/health')) {
          return healthOkResponse()
        }
        if (
          url.includes('/api/player/status') &&
          (!init || init.method === 'GET' || !init.method)
        ) {
          return playerStatusResponse(snapshot)
        }
        if (url.includes('/api/player/seek') && init?.method === 'POST') {
          const body = JSON.parse(String(init.body)) as { target: string }
          return {
            ok: true,
            json: async () => ({
              code: 0,
              msg: 'ok',
              data: makeSnapshot({
                position_seconds: Number(body.target),
                current_song: snapshot.current_song,
              }),
            }),
          }
        }
        return { ok: false, status: 404, json: async () => ({}) }
      },
    )
    vi.stubGlobal('fetch', fetchMock)

    renderWithProviders(
      <AppShell>
        <div>主内容</div>
      </AppShell>,
    )

    await waitFor(() => {
      expect(within(getPlayerBar()).getByTestId('seek-bar')).toBeEnabled()
    })

    const seek = within(getPlayerBar()).getByTestId('seek-bar')
    fireEvent.change(seek, { target: { value: '42' } })
    fireEvent.mouseUp(seek)

    await waitFor(() => {
      const seekCalls = fetchMock.mock.calls.filter(([input, init]) => {
        return (
          String(input).includes('/api/player/seek') &&
          (init as RequestInit | undefined)?.method === 'POST'
        )
      })
      expect(seekCalls.length).toBeGreaterThan(0)
      const body = JSON.parse(
        String((seekCalls[0]?.[1] as RequestInit).body),
      ) as { target: string }
      expect(Number(body.target)).toBeCloseTo(42, 0)
    })
  })

  it('断连时 PlayerBar 控件 disabled', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/system/health')) {
          return {
            ok: false,
            status: 503,
            json: async () => ({ code: 503, msg: 'down' }),
          }
        }
        if (url.includes('/api/player/status')) {
          return {
            ok: false,
            status: 503,
            json: async () => ({ code: 503, msg: 'down' }),
          }
        }
        return { ok: false, status: 404, json: async () => ({}) }
      }),
    )

    usePlaybackStore.getState().applySnapshot(makeSnapshot())

    renderWithProviders(
      <AppShell>
        <div>主内容</div>
      </AppShell>,
    )

    await waitFor(() => {
      expect(screen.getByTestId('connection-status')).toHaveTextContent(
        '未连接 daemon',
      )
    })

    const bar = getPlayerBar()
    expect(within(bar).getByTestId('play-pause-button')).toBeDisabled()
    expect(within(bar).getByTestId('seek-bar')).toBeDisabled()
  })

  it('打开/关闭移动导航抽屉', async () => {
    const user = userEvent.setup()
    const snapshot = makeSnapshot()
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.includes('/api/system/health')) {
          return healthOkResponse()
        }
        if (url.includes('/api/player/status')) {
          return playerStatusResponse(snapshot)
        }
        if (url.includes('/api/tasks')) {
          return {
            ok: true,
            json: async () => ({ code: 0, msg: 'ok', data: { task: null } }),
          }
        }
        return { ok: false, status: 404, json: async () => ({}) }
      }),
    )

    renderWithProviders(
      <AppShell>
        <div>主内容</div>
      </AppShell>,
    )

    expect(screen.getByTestId('desktop-sidebar')).toBeInTheDocument()
    expect(screen.queryByTestId('mobile-nav-drawer')).not.toBeInTheDocument()

    await user.click(screen.getByTestId('nav-menu-button'))
    expect(screen.getByTestId('mobile-nav-drawer')).toBeInTheDocument()
    expect(screen.getByTestId('mobile-nav-panel')).toBeInTheDocument()
    expect(screen.getByTestId('player-bar')).toBeInTheDocument()

    await user.click(screen.getByTestId('nav-drawer-close'))
    expect(screen.queryByTestId('mobile-nav-drawer')).not.toBeInTheDocument()
  })
})
