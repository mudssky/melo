import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as apiClient from '../../api/client'
import { DownloadView } from './DownloadView'
import * as downloadApi from './downloadApi'

vi.mock('./downloadApi', async (importOriginal) => {
  const actual = await importOriginal<typeof downloadApi>()
  return {
    ...actual,
    fetchDownloaderStatus: vi.fn(),
    probeDownloadUrl: vi.fn(),
    submitDownload: vi.fn(),
    listDownloadTasks: vi.fn(),
    retryDownloadTask: vi.fn(),
    updateManagedFfmpeg: vi.fn(),
    updateManagedYtdlp: vi.fn(),
  }
})

vi.mock('../../api/client', async (importOriginal) => {
  const actual = await importOriginal<typeof apiClient>()
  return {
    ...actual,
    createApiClient: vi.fn(),
  }
})

function makeTask(
  overrides: Partial<downloadApi.MediaDownloadTaskRecord>,
): downloadApi.MediaDownloadTaskRecord {
  return {
    id: 'dl_task_1',
    jobloom_job_id: 'job_1',
    jobloom_run_id: null,
    url: 'https://www.bilibili.com/video/BV1demo',
    source_platform: 'bilibili',
    source_id: 'BV1demo',
    mode: 'audio_only',
    title: '测试歌曲',
    artist: '测试艺人',
    album: null,
    uploader: '测试UP',
    cover_url: null,
    target_dir: '/music',
    status: 'queued',
    phase: 'queued',
    progress_percent: 0,
    output_audio_path: null,
    output_mv_path: null,
    output_danmaku_path: null,
    output_lyrics_path: null,
    song_id: null,
    error_message: null,
    created_at: '2026-12-31T10:00:00Z',
    updated_at: '2026-12-31T10:00:00Z',
    ...overrides,
  }
}

function renderDownloadView(onNotify = vi.fn()) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <DownloadView onNotify={onNotify} />
    </QueryClientProvider>,
  )
}

describe('DownloadView', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    vi.mocked(downloadApi.fetchDownloaderStatus).mockResolvedValue({
      ytdlp_available: true,
      ytdlp_version: '2026.08.19',
      ytdlp_source: 'system_path',
      ytdlp_path: '/usr/local/bin/yt-dlp',
      ytdlp_managed_installed: false,
      ffmpeg_available: true,
      ffmpeg_version: 'ffmpeg version 9.1',
      ffmpeg_source: 'system_path',
      ffmpeg_path: '/usr/bin/ffmpeg',
      default_download_dir: '/data/melo/downloads',
      default_root_id: 2,
    })
    vi.mocked(downloadApi.listDownloadTasks).mockResolvedValue({
      items: [
        makeTask({
          id: 'dl_done_1',
          mode: 'audio_with_mv',
          status: 'completed',
          phase: 'completed',
          progress_percent: 100,
          title: '测试演唱会',
          artist: '示例艺人',
          uploader: '某搬运UP',
          target_dir: '/music/OST',
          output_audio_path: '/music/OST/测试演唱会.m4a',
          output_mv_path: '/music/OST/测试演唱会.mv.mp4',
          output_danmaku_path: '/music/OST/测试演唱会.danmaku.xml',
          song_id: 42,
        }),
        makeTask({
          id: 'dl_fail_2',
          jobloom_job_id: 'job_2',
          url: 'https://www.youtube.com/watch?v=demo',
          source_platform: 'youtube',
          source_id: 'demo',
          status: 'failed',
          phase: 'failed',
          title: '失败样例',
          artist: 'Artist',
          uploader: 'Channel',
          error_message: 'network timeout',
        }),
      ],
    })
    vi.mocked(apiClient.createApiClient).mockReturnValue({
      GET: vi.fn().mockResolvedValue({
        data: {
          code: 0,
          msg: 'ok',
          data: {
            items: [
              {
                id: 1,
                name: '主曲库',
                path: '/music',
                read_only: false,
                enabled: true,
              },
              {
                id: 2,
                name: '下载收歌',
                path: '/data/melo/downloads',
                read_only: false,
                enabled: true,
              },
            ],
          },
        },
      }),
    } as never)
  })

  it('probes URL, configures MV + frame + custom fields override, and submits download', async () => {
    vi.mocked(downloadApi.probeDownloadUrl).mockResolvedValue({
      url: 'https://www.bilibili.com/video/BV1test',
      source_platform: 'bilibili',
      title: '现场翻唱合集',
      uploader: '搬运UP主',
      thumbnail_url: null,
      duration_seconds: 215,
      is_playlist: false,
      has_danmaku: true,
      subtitles: [{ lang: 'zh-CN', label: '中文', auto_generated: false }],
      entries: [
        {
          index: 1,
          url: 'https://www.bilibili.com/video/BV1test',
          source_id: 'BV1test',
          title: '现场翻唱合集',
          uploader: '搬运UP主',
          duration_seconds: 215,
          thumbnail_url: null,
        },
      ],
    })
    vi.mocked(downloadApi.submitDownload).mockResolvedValue({
      run_id: null,
      tasks: [
        makeTask({
          id: 'dl_new_1',
          jobloom_job_id: 'job_new_1',
          url: 'https://www.bilibili.com/video/BV1test',
          source_id: 'BV1test',
          mode: 'audio_with_mv',
          title: '现场翻唱合集',
          artist: '示例原唱',
          uploader: '搬运UP主',
          target_dir: '/music/OST',
        }),
      ],
    })

    const onNotify = vi.fn()
    renderDownloadView(onNotify)

    await waitFor(() => {
      expect(screen.getByText(/yt-dlp 2026\.08\.19/)).toBeTruthy()
    })

    const input = screen.getByPlaceholderText(/粘贴 Bilibili BV/)
    fireEvent.change(input, {
      target: { value: 'https://www.bilibili.com/video/BV1test' },
    })
    fireEvent.click(screen.getByRole('button', { name: '解析链接' }))

    await waitFor(() => {
      expect(screen.getByText('现场翻唱合集')).toBeTruthy()
    })

    fireEvent.click(screen.getByText('最高音质原轨 + 保留 MV 视频'))
    fireEvent.change(screen.getByPlaceholderText('留空使用 UP 主名'), {
      target: { value: '示例原唱' },
    })
    fireEvent.change(screen.getByPlaceholderText('留空直接放根目录'), {
      target: { value: 'OST' },
    })
    fireEvent.change(
      screen.getByPlaceholderText('例如 15（截取第 15 秒静帧）'),
      {
        target: { value: '12.5' },
      },
    )
    fireEvent.change(
      screen.getByPlaceholderText('例如 series=OST, source=YouTube'),
      {
        target: { value: 'series=OST, mood=Live' },
      },
    )

    fireEvent.click(screen.getByRole('button', { name: /加入后台下载/ }))

    await waitFor(() => {
      expect(downloadApi.submitDownload).toHaveBeenCalledWith(
        expect.objectContaining({
          source_platform: 'bilibili',
          mode: 'audio_with_mv',
          root_id: 2,
          sub_dir: 'OST',
          cover_frame_seconds: 12.5,
          subtitle_lang: 'zh-CN',
          save_danmaku: true,
          lock_auto_scrape: true,
          custom_fields: { series: 'OST', mood: 'Live' },
          entries: [
            expect.objectContaining({
              title: '现场翻唱合集',
              artist: '示例原唱',
              uploader: '搬运UP主',
            }),
          ],
        }),
      )
    })
  })

  it('renders completed and failed tasks and triggers retry', async () => {
    vi.mocked(downloadApi.retryDownloadTask).mockResolvedValue(
      makeTask({
        id: 'dl_fail_2',
        jobloom_job_id: 'job_retry_2',
        url: 'https://www.youtube.com/watch?v=demo',
        source_platform: 'youtube',
        source_id: 'demo',
        title: '失败样例',
        artist: 'Artist',
        uploader: 'Channel',
      }),
    )

    renderDownloadView()

    await waitFor(() => {
      expect(screen.getByText('测试演唱会')).toBeTruthy()
      expect(screen.getByText('失败样例')).toBeTruthy()
    })

    fireEvent.click(screen.getByRole('button', { name: '重试' }))

    await waitFor(() => {
      expect(downloadApi.retryDownloadTask).toHaveBeenCalledWith('dl_fail_2')
    })
  })

  it('triggers one-click managed yt-dlp update from header button', async () => {
    vi.mocked(downloadApi.updateManagedYtdlp).mockResolvedValue({
      version: '2026.12.31',
      path: '/data/melo/tools/yt-dlp',
      source: 'managed',
      sha256: 'abc',
    })

    const onNotify = vi.fn()
    renderDownloadView(onNotify)

    await waitFor(() => {
      expect(screen.getByRole('button', { name: '更新 yt-dlp' })).toBeTruthy()
    })
    fireEvent.click(screen.getByRole('button', { name: '更新 yt-dlp' }))

    await waitFor(() => {
      expect(downloadApi.updateManagedYtdlp).toHaveBeenCalledTimes(1)
    })
  })

  it('shows one-click install ffmpeg button when ffmpeg is missing', async () => {
    vi.mocked(downloadApi.fetchDownloaderStatus).mockResolvedValueOnce({
      ytdlp_available: true,
      ytdlp_version: '2026.08.19',
      ytdlp_source: 'system_path',
      ytdlp_path: '/usr/local/bin/yt-dlp',
      ytdlp_managed_installed: false,
      ffmpeg_available: false,
      ffmpeg_version: null,
      ffmpeg_source: 'missing',
      ffmpeg_path: null,
      default_download_dir: '/data/melo/downloads',
      default_root_id: 2,
    })
    vi.mocked(downloadApi.updateManagedFfmpeg).mockResolvedValue({
      version: 'ffmpeg version 6.1.1',
      path: '/data/melo/tools/ffmpeg',
      source: 'managed',
      sha256: 'def',
    })

    const onNotify = vi.fn()
    renderDownloadView(onNotify)

    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: '一键安装 ffmpeg' }),
      ).toBeTruthy()
    })
    fireEvent.click(screen.getByRole('button', { name: '一键安装 ffmpeg' }))

    await waitFor(() => {
      expect(downloadApi.updateManagedFfmpeg).toHaveBeenCalledTimes(1)
    })
  })
})
