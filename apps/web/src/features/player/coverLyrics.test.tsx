import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { setStoredApiToken } from '@/api/client'
import { songArtworkUrl, songStreamUrl } from '@/api/library'
import { DetailDrawer, resolveLyricsPlainText } from '@/components/DetailDrawer'
import { CoverArt } from '@/features/player/CoverArt'

afterEach(() => {
  cleanup()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  localStorage.clear()
})

describe('songArtworkUrl', () => {
  it('构造 artwork 路径并在有 token 时附加 query', () => {
    const bare = songArtworkUrl(42)
    expect(bare.includes('/api/library/songs/42/artwork')).toBe(true)
    setStoredApiToken('tok&en')
    expect(songArtworkUrl(42)).toContain('token=tok%26en')
    expect(songStreamUrl(1)).toContain('/stream')
  })
})

describe('CoverArt', () => {
  it('有 src 时渲染 img；onError 降级图标', () => {
    render(<CoverArt title="Sparkle" src="https://example.test/a.png" />)
    const img = screen.getByTestId('cover-art-img')
    expect(img).toBeInTheDocument()
    expect(screen.getByTestId('cover-art')).toHaveAttribute(
      'data-has-image',
      'true',
    )
    fireEvent.error(img)
    expect(screen.getByTestId('cover-art-fallback')).toBeInTheDocument()
    expect(screen.getByTestId('cover-art')).toHaveAttribute(
      'data-has-image',
      'false',
    )
  })

  it('无 src 时直接图标', () => {
    render(<CoverArt title="Empty" />)
    expect(screen.getByTestId('cover-art-fallback')).toBeInTheDocument()
    expect(screen.queryByTestId('cover-art-img')).not.toBeInTheDocument()
  })
})

describe('resolveLyricsPlainText', () => {
  it('优先 detail.lyrics，其次 API plain/timed', () => {
    expect(
      resolveLyricsPlainText(
        {
          id: 1,
          title: 'A',
          path: '/a',
          lyrics: 'from detail',
          lyrics_source_kind: 'embedded',
        },
        {
          song_id: 1,
          plain: 'from api',
          timed: [],
          lyrics_source_kind: 'file',
        },
      ),
    ).toBe('from detail')

    expect(
      resolveLyricsPlainText(
        {
          id: 1,
          title: 'A',
          path: '/a',
          lyrics: null,
          lyrics_source_kind: 'none',
        },
        {
          song_id: 1,
          plain: 'api plain',
          timed: [],
          lyrics_source_kind: 'file',
        },
      ),
    ).toBe('api plain')

    expect(
      resolveLyricsPlainText(null, {
        song_id: 1,
        timed: [
          { timestamp_seconds: 0, text: 'line1' },
          { timestamp_seconds: 1, text: 'line2' },
        ],
        lyrics_source_kind: 'lrc',
      }),
    ).toBe('line1\nline2')
  })
})

describe('DetailDrawer lyrics/cover', () => {
  it('有 detail.lyrics 时展示 plain 且不请求 lyrics API', async () => {
    const fetchMock = vi.fn()
    vi.stubGlobal('fetch', fetchMock)

    render(
      <DetailDrawer
        open
        onClose={() => undefined}
        detail={{
          id: 9,
          title: 'Blue Bird',
          path: '/music/9.mp3',
          lyrics: '啦啦啦',
          lyrics_source_kind: 'embedded',
          duration_seconds: 200,
        }}
      />,
    )

    expect(screen.getByTestId('detail-cover')).toBeInTheDocument()
    expect(screen.getByTestId('cover-art')).toBeInTheDocument()
    expect(screen.getByTestId('lyrics-plain')).toHaveTextContent('啦啦啦')
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('无 detail.lyrics 时请求 lyrics API 并展示', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.includes('/lyrics')) {
        return {
          ok: true,
          json: async () => ({
            code: 0,
            msg: 'ok',
            data: {
              song_id: 3,
              plain: null,
              lyrics: null,
              timed: [
                { timestamp_seconds: 0.5, text: 'first' },
                { timestamp_seconds: 2, text: 'second' },
              ],
              lyrics_source_kind: 'lrc',
            },
          }),
        }
      }
      return {
        ok: false,
        status: 404,
        json: async () => ({ code: 404, msg: 'no' }),
      }
    })
    vi.stubGlobal('fetch', fetchMock)

    render(
      <DetailDrawer
        open
        onClose={() => undefined}
        detail={{
          id: 3,
          title: 'Again',
          path: '/music/3.mp3',
          lyrics: null,
          lyrics_source_kind: 'none',
        }}
      />,
    )

    await waitFor(() => {
      expect(screen.getByTestId('lyrics-timed')).toBeInTheDocument()
    })
    expect(screen.getByText('first')).toBeInTheDocument()
    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining('/api/library/songs/3/lyrics'),
      expect.anything(),
    )
  })

  it('无词时显示空态', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({
        ok: true,
        json: async () => ({
          code: 0,
          msg: 'ok',
          data: {
            song_id: 1,
            plain: null,
            lyrics: null,
            timed: [],
            lyrics_source_kind: 'none',
          },
        }),
      })),
    )

    render(
      <DetailDrawer
        open
        onClose={() => undefined}
        detail={{
          id: 1,
          title: 'Empty',
          path: '/x',
          lyrics: '',
          lyrics_source_kind: 'none',
        }}
      />,
    )

    await waitFor(() => {
      expect(screen.getByTestId('lyrics-empty')).toBeInTheDocument()
    })
  })
})
