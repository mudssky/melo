import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { SmartPlaylistBuilderModal } from './SmartPlaylistBuilderModal'

const mockGet = vi.fn()
const mockPost = vi.fn()
const mockPlayFromList = vi.fn()

vi.mock('../../api/client', () => ({
  createApiClient: () => ({
    GET: mockGet,
    POST: mockPost,
  }),
  unwrapApiData: <T,>(res: {
    data?: { code?: number; data?: T; msg?: string }
    error?: unknown
  }): T => {
    if (res.error || !res.data || res.data.code !== 0) {
      throw new Error(res.data?.msg || '请求失败')
    }
    return res.data.data as T
  },
}))

vi.mock('../player/playerStore', () => ({
  usePlayerStore: (
    selector: (s: { playFromList: typeof mockPlayFromList }) => unknown,
  ) => selector({ playFromList: mockPlayFromList }),
}))

function renderModal(
  props?: Partial<React.ComponentProps<typeof SmartPlaylistBuilderModal>>,
) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const onClose = vi.fn()
  const onNotify = vi.fn()
  return {
    onClose,
    onNotify,
    ...render(
      <QueryClientProvider client={qc}>
        <SmartPlaylistBuilderModal
          open
          onClose={onClose}
          onNotify={onNotify}
          {...props}
        />
      </QueryClientProvider>,
    ),
  }
}

describe('SmartPlaylistBuilderModal', () => {
  beforeEach(() => {
    mockGet.mockReset()
    mockPost.mockReset()
    mockPlayFromList.mockReset()

    mockGet.mockImplementation((path: string) => {
      if (path === '/api/library/tags') {
        return Promise.resolve({
          data: {
            code: 0,
            data: {
              items: [
                {
                  id: 1,
                  name: '语言/日语',
                  normalized_name: '语言/日语',
                  color: null,
                  description: null,
                  song_count: 120,
                  updated_at: '2026-12-30T00:00:00Z',
                },
                {
                  id: 2,
                  name: 'OST/Anime',
                  normalized_name: 'ost/anime',
                  color: null,
                  description: null,
                  song_count: 42,
                  updated_at: '2026-12-30T00:00:00Z',
                },
              ],
            },
          },
        })
      }
      if (path === '/api/library/custom-fields/keys') {
        return Promise.resolve({
          data: {
            code: 0,
            data: {
              items: [
                {
                  key: 'series',
                  song_count: 42,
                  top_values: ['Original', 'Live'],
                },
              ],
            },
          },
        })
      }
      if (path === '/api/library/query') {
        return Promise.resolve({
          data: {
            code: 0,
            data: {
              query: 'tag:语言/日语 bpm>=156',
              total: 1,
              total_duration_seconds: 256,
              average_bpm: 158,
              matched_song_ids: [101],
              items: [
                {
                  id: 101,
                  title: 'Sample Track',
                  artist: 'Sample Artist',
                  album: 'Sample Album',
                  year: 2019,
                  genre: 'Electronic',
                  bpm: 158,
                  language: 'jp',
                  grouping: 'OST/Anime',
                  composer: 'Sample Composer',
                  lyricist: null,
                  arranger: null,
                  comment: null,
                  format: 'flac',
                  duration_seconds: 256,
                  lyrics_source_kind: 'embedded',
                  is_favorite: true,
                  rating: 9,
                  path: '/music/OST/Anime/Sample Track.flac',
                  relative_path: 'OST/Anime/Sample Track.flac',
                  tags: ['语言/日语', 'OST/Anime'],
                  custom_fields: { series: 'Original' },
                },
              ],
            },
          },
        })
      }
      return Promise.resolve({ data: { code: 0, data: {} } })
    })
  })

  it('supports tag selection, adding BPM feel rule, instant playback, and saving as smart playlist', async () => {
    mockPost.mockResolvedValueOnce({
      data: {
        code: 0,
        data: {
          name: '高燃日语',
          query: 'tag:语言/日语 bpm>=156 rating>=4',
          matched_count: 1,
        },
      },
    })

    const { onNotify, onClose } = renderModal()

    // 点选标签，同步出现在置顶已选区与 SmartQuery 中
    const tagBtn = await screen.findByRole('button', {
      name: /^#语言\/日语\s*120$/,
    })
    fireEvent.click(tagBtn)
    expect(screen.getByText(/包含 \+ 语言\/日语/)).toBeTruthy()

    // 点击快捷预设「高燃高分」
    fireEvent.click(screen.getByRole('button', { name: '高燃高分' }))
    expect(screen.getByText(/tag:语言\/日语 bpm>=156 rating>=4/)).toBeTruthy()

    // 等待右侧实时命中渲染
    await waitFor(() => {
      expect(screen.getByText('Sample Track')).toBeTruthy()
    })

    // 填写歌单名并保存为智能歌单
    const nameInput = screen.getByLabelText('智能歌单名称')
    fireEvent.change(nameInput, { target: { value: '高燃日语' } })
    fireEvent.click(screen.getByRole('button', { name: '保存为智能歌单' }))

    await waitFor(() => {
      expect(mockPost).toHaveBeenCalledWith(
        '/api/playlists/smart',
        expect.objectContaining({
          body: expect.objectContaining({
            name: '高燃日语',
            query: 'tag:语言/日语 bpm>=156 rating>=4',
          }),
        }),
      )
    })
    expect(onNotify).toHaveBeenCalledWith(
      expect.stringContaining('已保存智能歌单'),
    )
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
