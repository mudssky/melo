import { QueryClient } from '@tanstack/react-query'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { libraryKeys } from '@/api/library'
import { playlistKeys } from '@/api/playlist'
import {
  connectJsonWs,
  connectLibraryWs,
  connectPlaylistWs,
  LIBRARY_WS_PATH,
  PLAYLISTS_WS_PATH,
  resolveWsUrl,
} from '@/api/ws'
import {
  absorbLibraryEvent,
  absorbPlaylistEvent,
  createDebouncedRunner,
  createEmptyInvalidatePlan,
  flushRealtimeInvalidations,
  parseLibraryWsEvent,
  parsePlaylistWsEvent,
} from '@/features/library/libraryRealtime'

describe('library / playlist WS event parsing', () => {
  it('解析 scan_completed', () => {
    const event = parseLibraryWsEvent(
      JSON.stringify({
        type: 'scan_completed',
        queued_count: 12,
        source_label: '/music',
      }),
    )
    expect(event).toEqual({
      type: 'scan_completed',
      queued_count: 12,
      source_label: '/music',
    })
  })

  it('解析 song_updated', () => {
    const event = parseLibraryWsEvent(
      JSON.stringify({ type: 'song_updated', song_id: 7 }),
    )
    expect(event).toEqual({ type: 'song_updated', song_id: 7 })
  })

  it('未知 library type 与坏 JSON 返回 null', () => {
    expect(
      parseLibraryWsEvent(JSON.stringify({ type: 'scan_progress', pct: 10 })),
    ).toBeNull()
    expect(parseLibraryWsEvent('not-json')).toBeNull()
    expect(
      parseLibraryWsEvent(JSON.stringify({ type: 'song_updated' })),
    ).toBeNull()
  })

  it('解析 playlist_mutated', () => {
    const event = parsePlaylistWsEvent(
      JSON.stringify({
        type: 'playlist_mutated',
        name: 'Favorites',
        kind: 'static',
        action: 'created',
      }),
    )
    expect(event).toEqual({
      type: 'playlist_mutated',
      name: 'Favorites',
      kind: 'static',
      action: 'created',
    })
  })

  it('未知 playlist type 返回 null', () => {
    expect(
      parsePlaylistWsEvent(JSON.stringify({ type: 'other', name: 'x' })),
    ).toBeNull()
  })
})

describe('invalidate plan + debounce', () => {
  beforeEach(() => {
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('scan + song 合并为 libraryAll 与 songIds', () => {
    const plan = createEmptyInvalidatePlan()
    absorbLibraryEvent(plan, {
      type: 'scan_completed',
      queued_count: 1,
      source_label: 'a',
    })
    absorbLibraryEvent(plan, { type: 'song_updated', song_id: 3 })
    absorbLibraryEvent(plan, { type: 'song_updated', song_id: 3 })
    expect(plan.libraryAll).toBe(true)
    expect([...plan.songIds]).toEqual([3])
  })

  it('playlist 事件标记 all + name', () => {
    const plan = createEmptyInvalidatePlan()
    absorbPlaylistEvent(plan, {
      type: 'playlist_mutated',
      name: 'Chill',
      kind: 'static',
      action: 'added',
    })
    expect(plan.playlistAll).toBe(true)
    expect([...plan.playlistNames]).toEqual(['Chill'])
  })

  it('flushRealtimeInvalidations 调用正确 queryKey', () => {
    const queryClient = new QueryClient()
    const spy = vi.spyOn(queryClient, 'invalidateQueries')
    const plan = createEmptyInvalidatePlan()
    absorbLibraryEvent(plan, { type: 'song_updated', song_id: 9 })
    absorbPlaylistEvent(plan, {
      type: 'playlist_mutated',
      name: 'A',
      kind: 'static',
      action: 'deleted',
    })

    flushRealtimeInvalidations(queryClient, plan)
    const keys = spy.mock.calls.map((call) => call[0]?.queryKey)
    expect(keys).toEqual(
      expect.arrayContaining([
        libraryKeys.all,
        libraryKeys.song(9),
        playlistKeys.all,
        playlistKeys.detail('A'),
      ]),
    )
  })

  it('防抖：多次 schedule 只 flush 一次', () => {
    const flush = vi.fn()
    const runner = createDebouncedRunner(flush, 400)
    runner.schedule()
    runner.schedule()
    runner.schedule()
    expect(flush).not.toHaveBeenCalled()
    vi.advanceTimersByTime(399)
    expect(flush).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(flush).toHaveBeenCalledTimes(1)
  })
})

describe('connect library/playlist paths', () => {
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
     * @param type 事件名
     * @param event 事件
     * @returns 无
     */
    dispatch(type: string, event: Event): void {
      this.listeners.get(type)?.forEach((listener) => {
        listener(event)
      })
    }

    /**
     * @returns 无
     */
    close(): void {
      this.readyState = MockWebSocket.CLOSED
      this.dispatch('close', new CloseEvent('close'))
    }
  }

  afterEach(() => {
    for (const socket of MockWebSocket.instances) {
      socket.close()
    }
    MockWebSocket.instances = []
    vi.unstubAllGlobals()
  })

  it('resolveWsUrl 覆盖 library / playlists 路径', () => {
    expect(resolveWsUrl(LIBRARY_WS_PATH).includes('/api/ws/library')).toBe(true)
    expect(resolveWsUrl(PLAYLISTS_WS_PATH).includes('/api/ws/playlists')).toBe(
      true,
    )
  })

  it('connectLibraryWs / connectPlaylistWs 使用正确 path 并转发消息', () => {
    vi.stubGlobal('WebSocket', MockWebSocket as unknown as typeof WebSocket)
    const libMessages: string[] = []
    const plMessages: string[] = []

    const lib = connectLibraryWs(
      {
        onMessage: (raw) => {
          libMessages.push(raw)
        },
      },
      { WebSocketImpl: MockWebSocket as unknown as typeof WebSocket },
    )
    const pl = connectPlaylistWs(
      {
        onMessage: (raw) => {
          plMessages.push(raw)
        },
      },
      { WebSocketImpl: MockWebSocket as unknown as typeof WebSocket },
    )

    expect(MockWebSocket.instances.length).toBe(2)
    expect(MockWebSocket.instances[0]?.url.includes(LIBRARY_WS_PATH)).toBe(true)
    expect(MockWebSocket.instances[1]?.url.includes(PLAYLISTS_WS_PATH)).toBe(
      true,
    )

    const libSocket = MockWebSocket.instances[0]
    const plSocket = MockWebSocket.instances[1]
    libSocket?.dispatch(
      'message',
      new MessageEvent('message', {
        data: JSON.stringify({ type: 'scan_completed', queued_count: 1 }),
      }),
    )
    plSocket?.dispatch(
      'message',
      new MessageEvent('message', {
        data: JSON.stringify({
          type: 'playlist_mutated',
          name: 'X',
          kind: 'static',
          action: 'created',
        }),
      }),
    )

    expect(libMessages).toHaveLength(1)
    expect(plMessages).toHaveLength(1)

    lib.close()
    pl.close()
  })

  it('connectJsonWs 可自定义 path', () => {
    vi.stubGlobal('WebSocket', MockWebSocket as unknown as typeof WebSocket)
    const session = connectJsonWs(
      '/api/ws/custom',
      { onMessage: () => undefined },
      { WebSocketImpl: MockWebSocket as unknown as typeof WebSocket },
    )
    expect(MockWebSocket.instances[0]?.url.includes('/api/ws/custom')).toBe(
      true,
    )
    session.close()
  })
})
