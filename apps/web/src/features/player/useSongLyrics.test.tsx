import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { cleanup, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { setApiBaseUrl } from '../../api/client'
import {
  SONG_LYRICS_STALE_TIME_MS,
  songLyricsQueryKey,
  useSongLyrics,
} from './useSongLyrics'

function LyricsProbe({
  songId,
  enabled = true,
}: {
  songId: number | null
  enabled?: boolean
}) {
  const { data } = useSongLyrics(songId, enabled)
  return <div data-testid="lyrics-text">{data?.raw ?? 'empty'}</div>
}

describe('useSongLyrics 统一歌词长缓存 Hook', () => {
  beforeEach(() => {
    window.localStorage.clear()
    setApiBaseUrl('http://127.0.0.1:38123')
  })

  afterEach(() => {
    cleanup()
    window.localStorage.clear()
    vi.restoreAllMocks()
  })

  it('多个组件共享同一缓存键并在 staleTime 内零重复请求', async () => {
    const fetchSpy = vi.spyOn(globalThis, 'fetch').mockResolvedValue(
      new Response(
        JSON.stringify({
          code: 0,
          msg: 'ok',
          data: {
            song_id: 42,
            raw: '[00:01.00]你好世界',
            lyrics: '你好世界',
            plain: '你好世界',
            timed: [{ timestamp_seconds: 1, text: '你好世界' }],
            lyrics_source_kind: 'embedded',
            lyrics_format: 'lrc',
            lyrics_source_path: null,
          },
        }),
        { status: 200, headers: { 'content-type': 'application/json' } },
      ),
    )

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })

    const { rerender } = render(
      <QueryClientProvider client={queryClient}>
        <LyricsProbe songId={42} />
      </QueryClientProvider>,
    )

    await waitFor(() => {
      expect(screen.getByTestId('lyrics-text').textContent).toBe(
        '[00:01.00]你好世界',
      )
    })
    expect(fetchSpy).toHaveBeenCalledTimes(1)

    // 切走再切回同一首歌：命中 5 分钟长缓存，不触发二次网络请求
    rerender(
      <QueryClientProvider client={queryClient}>
        <LyricsProbe songId={null} />
      </QueryClientProvider>,
    )
    rerender(
      <QueryClientProvider client={queryClient}>
        <LyricsProbe songId={42} />
      </QueryClientProvider>,
    )

    await waitFor(() => {
      expect(screen.getByTestId('lyrics-text').textContent).toBe(
        '[00:01.00]你好世界',
      )
    })
    expect(fetchSpy).toHaveBeenCalledTimes(1)
    expect(SONG_LYRICS_STALE_TIME_MS).toBeGreaterThanOrEqual(5 * 60_000)
    expect(songLyricsQueryKey(42)).toEqual(['song-lyrics', 42])
  })
})
