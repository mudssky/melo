import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  formatArtworkSourceLabel,
  formatLyricsSourceLabel,
  formatMetadataSourceLabel,
  resolveEffectiveAssetDestination,
  resolveEffectiveMetadataDestination,
  TagEditorDrawer,
} from './TagEditorDrawer'

const mockGet = vi.fn()
const mockPatch = vi.fn()
const mockPost = vi.fn()
const mockPut = vi.fn()

vi.mock('../../api/client', async () => {
  const actual =
    await vi.importActual<typeof import('../../api/client')>('../../api/client')
  return {
    ...actual,
    createApiClient: () => ({
      GET: mockGet,
      PATCH: mockPatch,
      POST: mockPost,
      PUT: mockPut,
    }),
    unwrapApiData: (resp: { data?: { data?: unknown } }) => resp.data?.data,
    buildSongArtworkUrl: (id: number, size: string) =>
      `/api/library/songs/${id}/artwork?size=${size}`,
  }
})

function createWrapper() {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })
  return ({ children }: { children: React.ReactNode }) => (
    <QueryClientProvider client={client}>{children}</QueryClientProvider>
  )
}

describe('TagEditorDrawer helpers', () => {
  it('formats source labels without misleading embedded-only wording', () => {
    expect(formatMetadataSourceLabel(false)).toBe('音频内嵌')
    expect(formatMetadataSourceLabel(true)).toBe('本地覆盖层（待同步）')
    expect(formatArtworkSourceLabel('sidecar')).toBe('外置 Sidecar')
    expect(formatArtworkSourceLabel('embedded')).toBe('音频内嵌')
    expect(formatArtworkSourceLabel('overlay')).toBe('本地覆盖层')
    expect(formatArtworkSourceLabel(null)).toBe('暂无封面')
    expect(formatLyricsSourceLabel('sidecar', 'qrc')).toBe(
      '外置 Sidecar · .qrc',
    )
    expect(formatLyricsSourceLabel('overlay', 'lrc')).toBe('本地覆盖层 · .lrc')
  })

  it('resolves follow and read-only fallback destinations accurately', () => {
    expect(
      resolveEffectiveAssetDestination('follow', 'embedded', false).resolved,
    ).toBe('embedded')
    expect(
      resolveEffectiveAssetDestination('follow', 'sidecar', false).resolved,
    ).toBe('sidecar')
    expect(
      resolveEffectiveAssetDestination('follow', 'none', false).resolved,
    ).toBe('sidecar')
    expect(
      resolveEffectiveAssetDestination('follow', 'embedded', true).resolved,
    ).toBe('overlay')
    expect(
      resolveEffectiveAssetDestination('sidecar', 'none', true).resolved,
    ).toBe('overlay')
    expect(
      resolveEffectiveAssetDestination('embedded', 'embedded', true).resolved,
    ).toBe('blocked')

    expect(resolveEffectiveMetadataDestination('overlay', false)).toContain(
      'SQLite 本地覆盖层',
    )
    expect(resolveEffectiveMetadataDestination('embedded', true)).toContain(
      '只读曲库自动安全回落',
    )
  })
})

describe('TagEditorDrawer component', () => {
  beforeEach(() => {
    mockGet.mockReset()
    mockPatch.mockReset()
    mockPost.mockReset()

    mockGet.mockImplementation(async (path: string) => {
      if (path === '/api/library/edit-policy') {
        return {
          response: { ok: true },
          data: {
            code: 0,
            data: {
              metadata_save_strategy: 'overlay',
              cover_save_strategy: 'follow',
              lyrics_save_strategy: 'sidecar',
            },
          },
        }
      }
      if (path === '/api/library/songs/{id}') {
        return {
          response: { ok: true },
          data: {
            code: 0,
            data: {
              id: 7,
              title: '星海',
              artist: 'Aimer',
              album: 'Starry',
              genre: 'J-Pop',
              path: '/music/star.mp3',
              lyrics: '[00:01.00]旧歌词',
              lyrics_source_kind: 'sidecar',
              metadata_source_kind: 'embedded',
              has_metadata_overlay: false,
              read_only: false,
              is_favorite: false,
              rating: 0,
            },
          },
        }
      }
      if (path === '/api/library/songs/{id}/lyrics') {
        return {
          response: { ok: true },
          data: {
            code: 0,
            data: {
              song_id: 7,
              lyrics_source_kind: 'sidecar',
              lyrics_format: 'lrc',
              timed: [],
            },
          },
        }
      }
      if (path === '/api/library/artwork/{owner_kind}/{owner_id}') {
        return {
          response: { ok: true },
          data: {
            code: 0,
            data: {
              owner_kind: 'song',
              owner_id: 7,
              source_kind: 'embedded',
              source_path: null,
            },
          },
        }
      }
      return { response: { ok: false }, data: null }
    })

    mockPatch.mockResolvedValue({
      response: { ok: true },
      data: {
        code: 0,
        data: {
          song_id: 7,
          title: '星海（新）',
          storage_mode: 'overlay',
          used_overlay_fallback: false,
        },
      },
    })
    mockPost.mockResolvedValue({
      response: { ok: true },
      data: {
        code: 0,
        data: {
          song_id: 7,
          storage_mode: 'sidecar',
          used_overlay_fallback: false,
          lyrics_updated: true,
          lyrics_storage_mode: 'sidecar',
          lyrics_used_overlay_fallback: false,
          lyrics_format: 'lrc',
          cover_updated: false,
        },
      },
    })
  })

  it('renders unified wording, loads persisted policy, and submits independent overrides', async () => {
    const onNotify = vi.fn()
    const onClose = vi.fn()
    const Wrapper = createWrapper()

    render(
      <Wrapper>
        <TagEditorDrawer
          target={{ id: 7, title: '星海', artist: 'Aimer' }}
          onClose={onClose}
          onNotify={onNotify}
        />
      </Wrapper>,
    )

    expect(screen.getByText('编辑歌曲信息')).toBeTruthy()
    expect(screen.queryByText(/仅内嵌/)).toBeNull()
    expect(
      screen.getByText('基础元数据（标题 / 艺人 / 专辑 / 流派）'),
    ).toBeTruthy()
    expect(screen.getByText('封面与歌词')).toBeTruthy()

    await waitFor(() => {
      expect(screen.getByText('封面：音频内嵌')).toBeTruthy()
      expect(screen.getByText('歌词：外置 Sidecar · .lrc')).toBeTruthy()
      expect(screen.getByText('封面落盘：智能跟随 → 音频内嵌')).toBeTruthy()
    })

    // 修改标题与歌词并提交，验证基础元数据走 overlay 且歌词走 sidecar
    const titleInput = screen.getByDisplayValue('星海')
    fireEvent.change(titleInput, { target: { value: '星海（新）' } })

    const lyricsArea = screen.getByDisplayValue('[00:01.00]旧歌词')
    fireEvent.change(lyricsArea, { target: { value: '[00:01.00]新歌词' } })

    fireEvent.click(screen.getByRole('button', { name: '保存修改' }))

    await waitFor(() => {
      expect(mockPatch).toHaveBeenCalledWith(
        '/api/library/songs/{id}/tags',
        expect.objectContaining({
          params: { path: { id: 7 } },
          body: expect.objectContaining({
            title: '星海（新）',
            strategy: 'overlay',
            allow_overlay_fallback: true,
          }),
        }),
      )
      expect(mockPost).toHaveBeenCalledWith(
        '/api/library/songs/{id}/assets',
        expect.objectContaining({
          params: { path: { id: 7 } },
          body: expect.objectContaining({
            lyrics_target: 'sidecar',
            lyrics: '[00:01.00]新歌词',
          }),
        }),
      )
      expect(onClose).toHaveBeenCalled()
    })
  })
})
