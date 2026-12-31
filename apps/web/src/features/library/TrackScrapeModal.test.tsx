import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { usePlayerStore } from '../player/playerStore'
import { useScrapePreviewStore } from '../player/scrapePreviewStore'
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

  it('支持封面高清大图灯箱、可读/原始歌词切换，以及无损进入与退出播放页实景预览', async () => {
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    useScrapePreviewStore.getState().clearPreview()
    usePlayerStore.setState({
      tracks: [
        {
          id: 99,
          title: '原播放歌曲',
          artist: '原艺人',
          album: '原专辑',
          durationSeconds: 200,
        },
      ],
      currentIndex: 0,
      playlistLabel: '我的歌单',
      positionSeconds: 68,
      durationSeconds: 200,
      isPlaying: false,
      repeatMode: 'list',
      immersiveOpen: false,
      scrapePreviewActive: false,
      scrapePreviewSuppressStats: false,
    })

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
            lyrics: '[00:12.00]旧歌词行',
            durationSeconds: 269,
            hasCover: false,
          }}
          onClose={vi.fn()}
          onSavedDirectly={vi.fn()}
          onNotify={vi.fn()}
        />
      </QueryClientProvider>,
    )

    // 1. 歌词默认进入可读预览（解析 YRC，无原始时间戳杂讯），并可切换原始文本与对比现有
    expect(await screen.findByText('候选 1000×1000')).toBeInTheDocument()
    expect(screen.getByText('晴天', { selector: 'div' })).toBeInTheDocument()
    expect(screen.getByText('Sunny Day')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: '原始文本' }))
    expect(
      screen.getByText(/\[12000,2000\]\(12000,500,0\)晴/),
    ).toBeInTheDocument()

    // 2. 点击「大图对比」可打开封面灯箱
    fireEvent.click(screen.getByRole('button', { name: /大图对比/ }))
    expect(
      screen.getByRole('dialog', { name: '高清封面大图对比' }),
    ).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: '关闭高清封面预览' }))

    // 3. 点击「播放页实景预览」：自动开启临时单曲循环试播、隔离统计、推送预览草稿
    fireEvent.click(screen.getByRole('button', { name: /播放页实景预览/ }))

    const preview = useScrapePreviewStore.getState()
    expect(preview.active).toBe(true)
    expect(preview.compareMode).toBe('new')
    expect(preview.draft?.songId).toBe(7)
    expect(preview.draft?.album).toBe('叶惠美')
    expect(preview.draft?.coverDataUrl).toBe('data:image/png;base64,AAAA')

    const playerDuring = usePlayerStore.getState()
    expect(playerDuring.scrapePreviewActive).toBe(true)
    expect(playerDuring.scrapePreviewSuppressStats).toBe(true)
    expect(playerDuring.immersiveOpen).toBe(true)
    expect(playerDuring.repeatMode).toBe('one')
    expect(playerDuring.isPlaying).toBe(true)
    expect(playerDuring.tracks[0]?.id).toBe(7)

    // 4. 切换原/新对比
    act(() => {
      useScrapePreviewStore.getState().toggleCompareMode()
    })
    expect(useScrapePreviewStore.getState().compareMode).toBe('original')

    // 5. 返回微调：无损恢复原播放列表、曲目进度、循环模式与沉浸页开关
    act(() => {
      useScrapePreviewStore.getState().returnToModal()
    })
    expect(useScrapePreviewStore.getState().active).toBe(false)
    const playerAfter = usePlayerStore.getState()
    expect(playerAfter.scrapePreviewActive).toBe(false)
    expect(playerAfter.scrapePreviewSuppressStats).toBe(false)
    expect(playerAfter.tracks[0]?.id).toBe(99)
    expect(playerAfter.playlistLabel).toBe('我的歌单')
    expect(playerAfter.positionSeconds).toBe(68)
    expect(playerAfter.repeatMode).toBe('list')
    expect(playerAfter.immersiveOpen).toBe(false)
  })
})
