import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { setApiBaseUrl } from '../../api/client'
import { useSkinStore } from '../theme/skinStore'
import {
  buildJobloomConsoleUrl,
  resolveJobloomTheme,
  TaskCenterPanel,
} from './TaskCenterPanel'

describe('TaskCenterPanel', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    setApiBaseUrl('')
    useSkinStore.setState({ skinId: 'studio-paper' })
  })

  it('maps Melo light/dark skins to JobLoom theme and builds slash-terminated console URLs', () => {
    expect(resolveJobloomTheme('studio-paper')).toBe('light')
    expect(resolveJobloomTheme('studio-obsidian')).toBe('dark')
    expect(buildJobloomConsoleUrl('', 'embed', 'light')).toBe(
      '/_jobloom/?layout=embed&theme=light&lang=zh-CN',
    )
    expect(
      buildJobloomConsoleUrl('http://127.0.0.1:38070///', 'standalone', 'dark'),
    ).toBe(
      'http://127.0.0.1:38070/_jobloom/?layout=standalone&theme=dark&lang=zh-CN',
    )
  })

  it('renders live schedule summary and toggles embedded JobLoom iframe', async () => {
    setApiBaseUrl('http://127.0.0.1:38070')
    useSkinStore.setState({ skinId: 'studio-obsidian' })
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url =
        typeof input === 'string'
          ? input
          : typeof input === 'object' && input !== null && 'url' in input
            ? String((input as { url: string }).url)
            : String(input)
      if (url.endsWith('/_jobloom/api/v1/health')) {
        return new Response(
          JSON.stringify({
            service_name: 'melo',
            backend_mode: 'sqlite',
            degraded: false,
            leadership: 'single',
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      if (url.endsWith('/_jobloom/api/v1/schedules')) {
        return new Response(
          JSON.stringify({
            schedules: [
              {
                id: 'library_scan',
                name: '曲库定时增量扫描',
                interval_seconds: 900,
                paused: false,
                enabled: true,
              },
            ],
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      if (url.includes('/api/scrape/reviews')) {
        return new Response(
          JSON.stringify({
            code: 0,
            msg: 'ok',
            data: {
              total: 1,
              items: [
                {
                  song_id: 7,
                  title: '晴天',
                  artist: '周杰伦',
                  auto_scrape_status: 'needs_review',
                  is_instrumental: false,
                  candidate: {
                    plugin_id: 'demo',
                    plugin_name: 'Demo Meta',
                    match_score: 0.72,
                    reason: 'version_conflict',
                    title: '晴天 (Live)',
                    artist: '周杰伦',
                  },
                },
              ],
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      return new Response('not found', { status: 404 })
    })

    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    render(
      <QueryClientProvider client={qc}>
        <TaskCenterPanel />
      </QueryClientProvider>,
    )

    expect(await screen.findByText('SQLITE · 运行正常')).toBeTruthy()
    expect(await screen.findByText('每 15 分钟')).toBeTruthy()
    expect(await screen.findByText('待人工复核（1）')).toBeTruthy()
    expect(screen.queryByTitle('JobLoom 任务中心')).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: /待人工复核（1）/ }))
    expect(await screen.findByText(/版本冲突（Live/)).toBeTruthy()

    fireEvent.click(screen.getByRole('button', { name: /展开内嵌控制台/ }))
    const iframe = screen.getByTitle('JobLoom 任务中心') as HTMLIFrameElement
    expect(iframe.getAttribute('src')).toBe(
      'http://127.0.0.1:38070/_jobloom/?layout=embed&theme=dark&lang=zh-CN',
    )

    fireEvent.click(screen.getByRole('button', { name: /收起控制台/ }))
    expect(screen.queryByTitle('JobLoom 任务中心')).toBeNull()
  })
})
