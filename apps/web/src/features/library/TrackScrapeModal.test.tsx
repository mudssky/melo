import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { buildChosenLyricsPayload, TrackScrapeModal } from './TrackScrapeModal'

const mockGet = vi.fn()
const mockPost = vi.fn()

vi.mock('../../api/client', async () => {
  const actual =
    await vi.importActual<typeof import('../../api/client')>('../../api/client')
  return {
    ...actual,
    createApiClient: () => ({
      GET: mockGet,
      POST: mockPost,
    }),
  }
})

describe('TrackScrapeModal 单曲聚合刮削工作台', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    mockGet.mockResolvedValue({
      data: {
        code: 0,
        msg: 'ok',
        data: {
          plugins: [
            {
              id: 'mock-scraper',
              name: 'Mock 刮削源',
              version: '1.0.0',
              description: '',
              author: '',
              capabilities: ['metadata', 'lyrics'],
              allowed_domains: ['127.0.0.1'],
              enabled: true,
              priority: 50,
            },
          ],
          report: { loaded: ['mock-scraper'], failed: [] },
        },
      },
    })
    mockPost.mockImplementation((path: string) => {
      if (path === '/api/plugins/scrape/search') {
        return Promise.resolve({
          data: {
            code: 0,
            msg: 'ok',
            data: {
              candidates: [
                {
                  plugin_id: 'mock-scraper',
                  plugin_name: 'Mock 刮削源',
                  match_score: 0.96,
                  external_id: 'song-42',
                  title: '晴天',
                  artist: '周杰伦',
                  album: '叶惠美',
                  year: 2003,
                  cover_url: 'http://127.0.0.1/cover.jpg',
                },
              ],
              errors: [],
            },
          },
        })
      }
      if (path === '/api/plugins/scrape/resolve') {
        return Promise.resolve({
          data: {
            code: 0,
            msg: 'ok',
            data: {
              lyrics_candidates: [
                {
                  id: 'song-42',
                  format: 'yrc',
                  verbatim_lyrics: '[12000,2000](12000,500,0)晴(12500,500,0)天',
                  translated_lyrics: '[00:12.00]Sunny Day',
                  plugin_id: 'mock-scraper',
                },
              ],
              selected_lyrics_plugin_id: 'mock-scraper',
              cover_preview_data_url: 'data:image/png;base64,AAAA',
              cover_mime: 'image/png',
              cover_width: 1000,
              cover_height: 1000,
              errors: [],
            },
          },
        })
      }
      return Promise.resolve({ data: { code: 0, msg: 'ok', data: {} } })
    })
  })

  it('buildChosenLyricsPayload 优先选择逐字歌词并按需合并译文', () => {
    const withTrans = buildChosenLyricsPayload(
      {
        format: 'krc',
        verbatim_lyrics: '[1000,800]<0,400,0>你<400,400,0>好',
        synced_lyrics: '[00:01.00]你好',
        translated_lyrics: '[00:01.00]Hello',
      },
      null,
      true,
    )
    expect(withTrans?.format).toBe('krc')
    expect(withTrans?.badge).toBe('逐字 KRC')
    expect(withTrans?.text).toContain('[00:01.00]Hello')

    const noTrans = buildChosenLyricsPayload(
      {
        format: 'krc',
        verbatim_lyrics: '[1000,800]<0,400,0>你<400,400,0>好',
        translated_lyrics: '[00:01.00]Hello',
      },
      null,
      false,
    )
    expect(noTrans?.text).not.toContain('Hello')
  })

  it('打开后自动聚合搜索并两阶段解析封面尺寸与逐字歌词，支持一键填入表单', async () => {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const onFillForm = vi.fn()
    const onClose = vi.fn()
    const onNotify = vi.fn()

    render(
      <QueryClientProvider client={qc}>
        <TrackScrapeModal
          open
          current={{
            songId: 7,
            title: '晴天',
            artist: '周杰伦',
            album: '',
            genre: '',
            year: '',
            bpm: '',
            language: '',
            grouping: '',
            composer: '',
            lyricist: '',
            arranger: '',
            comment: '',
            lyrics: '',
            hasCover: false,
          }}
          onClose={onClose}
          onFillForm={onFillForm}
          onSavedDirectly={vi.fn()}
          onNotify={onNotify}
        />
      </QueryClientProvider>,
    )

    expect(await screen.findByText('候选 1000×1000')).toBeInTheDocument()
    expect(screen.getByText('逐字 YRC')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /填入编辑表单/ }))
    await waitFor(() => {
      expect(onFillForm).toHaveBeenCalledWith(
        expect.objectContaining({
          album: '叶惠美',
          year: '2003',
          coverDataUrl: 'data:image/png;base64,AAAA',
          lyricsFormat: 'yrc',
        }),
      )
      expect(onClose).toHaveBeenCalled()
    })
  })
})
