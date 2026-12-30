import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { OrganizePathsPanel } from './OrganizePathsPanel'

const mockGet = vi.fn()
const mockPost = vi.fn()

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

function renderPanel(onOpenRootsTab = vi.fn(), onNotify = vi.fn()) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return {
    onOpenRootsTab,
    onNotify,
    ...render(
      <QueryClientProvider client={qc}>
        <OrganizePathsPanel
          onNotify={onNotify}
          onOpenRootsTab={onOpenRootsTab}
        />
      </QueryClientProvider>,
    ),
  }
}

describe('OrganizePathsPanel', () => {
  beforeEach(() => {
    mockGet.mockReset()
    mockPost.mockReset()
    mockGet.mockImplementation((path: string) => {
      if (path === '/api/library/organize/presets') {
        return Promise.resolve({
          data: {
            code: 0,
            data: {
              presets: [
                {
                  id: 'keep_top_dir',
                  label: '保留顶层分类目录',
                  template: '{{top_dir}}/{{title}} - {{artist}}',
                  description: '保留顶层目录',
                },
              ],
              variables: [
                {
                  name: 'top_dir',
                  token: '{{top_dir}}',
                  description: '顶层目录',
                  example: 'AnimeSongs',
                },
              ],
            },
          },
        })
      }
      if (path === '/api/library/roots') {
        return Promise.resolve({
          data: {
            code: 0,
            data: {
              items: [
                {
                  id: 1,
                  path: '/music',
                  name: '主曲库',
                  read_only: false,
                  enabled: true,
                },
              ],
            },
          },
        })
      }
      return Promise.resolve({ data: { code: 0, data: {} } })
    })
  })

  it('loads presets, previews read-only blocked diff, and lets user jump to roots tab', async () => {
    mockPost.mockResolvedValueOnce({
      data: {
        code: 0,
        data: {
          template: '{{top_dir}}/{{title}} - {{artist}}',
          plan_hash: 'abc123456789',
          total_songs: 1,
          will_move_count: 0,
          conflict_renamed_count: 0,
          unchanged_count: 0,
          read_only_blocked_count: 1,
          skipped_conflict_count: 0,
          skipped_missing_count: 0,
          skipped_no_root_count: 0,
          sidecar_operations_count: 0,
          blocked_by_read_only: true,
          truncated: false,
          items: [
            {
              song_id: 10,
              title: '晴天',
              artist: '周杰伦',
              album: '叶惠美',
              source_path: '/music/AnimeSongs/raw.flac',
              target_path: '/music/AnimeSongs/晴天 - 周杰伦.flac',
              source_relative: 'AnimeSongs/raw.flac',
              target_relative: 'AnimeSongs/晴天 - 周杰伦.flac',
              source_root_id: 1,
              target_root_id: 1,
              status: 'skipped_read_only',
              reason: '源目录处于只读保护状态',
              sidecars: [],
            },
          ],
        },
      },
    })

    const { onOpenRootsTab } = renderPanel()

    const presetBtn = await screen.findByRole('button', {
      name: '保留顶层分类目录',
    })
    fireEvent.click(presetBtn)

    const input = screen.getByLabelText(/路径模板/) as HTMLInputElement
    expect(input.value).toBe('{{top_dir}}/{{title}} - {{artist}}')

    fireEvent.click(screen.getByRole('button', { name: '预览变更 Diff' }))

    await waitFor(() => {
      expect(screen.getByText(/处于只读保护状态，当前仅允许预览/)).toBeTruthy()
    })
    expect(screen.queryByRole('button', { name: /执行整理/ })).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: '去目录管理解锁写回' }))
    expect(onOpenRootsTab).toHaveBeenCalledTimes(1)
  })

  it('requires two-step confirmation before calling apply with expected_plan_hash', async () => {
    mockPost
      .mockResolvedValueOnce({
        data: {
          code: 0,
          data: {
            template: '{{album_artist}}/{{album}}/{{track_number}} - {{title}}',
            plan_hash: 'planhash9988',
            total_songs: 1,
            will_move_count: 1,
            conflict_renamed_count: 0,
            unchanged_count: 0,
            read_only_blocked_count: 0,
            skipped_conflict_count: 0,
            skipped_missing_count: 0,
            skipped_no_root_count: 0,
            sidecar_operations_count: 1,
            blocked_by_read_only: false,
            truncated: false,
            items: [
              {
                song_id: 20,
                title: '晴天',
                artist: '周杰伦',
                album: '叶惠美',
                source_path: '/music/raw.flac',
                target_path: '/music/周杰伦/叶惠美/01 - 晴天.flac',
                source_relative: 'raw.flac',
                target_relative: '周杰伦/叶惠美/01 - 晴天.flac',
                source_root_id: 1,
                target_root_id: 1,
                status: 'move',
                reason: null,
                sidecars: [
                  {
                    action: 'move_lyrics',
                    source_path: '/music/raw.lrc',
                    target_path: '/music/周杰伦/叶惠美/01 - 晴天.lrc',
                  },
                ],
              },
            ],
          },
        },
      })
      .mockResolvedValueOnce({
        data: {
          code: 0,
          data: {
            plan_hash: 'planhash9988',
            moved_songs: 1,
            moved_sidecars: 1,
            unchanged_songs: 0,
            skipped_songs: 0,
            failed_songs: 0,
            pruned_empty_dirs: 0,
            errors: [],
          },
        },
      })

    const { onNotify } = renderPanel()

    fireEvent.click(screen.getByRole('button', { name: '预览变更 Diff' }))
    const step1 = await screen.findByRole('button', {
      name: '执行整理（1 首）',
    })
    fireEvent.click(step1)

    // 第一次点击只展开二次确认，尚未触发 apply 请求
    expect(mockPost).toHaveBeenCalledTimes(1)

    const step2 = screen.getByRole('button', { name: '确认立即执行整理' })
    fireEvent.click(step2)

    await waitFor(() => {
      expect(mockPost).toHaveBeenCalledTimes(2)
    })
    expect(mockPost).toHaveBeenLastCalledWith(
      '/api/library/organize/apply',
      expect.objectContaining({
        body: expect.objectContaining({
          expected_plan_hash: 'planhash9988',
        }),
      }),
    )
    await waitFor(() => {
      expect(onNotify).toHaveBeenCalledWith(
        expect.stringContaining('已整理 1 首曲目'),
      )
    })
  })
})
