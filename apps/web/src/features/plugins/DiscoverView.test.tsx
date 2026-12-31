import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { setApiBaseUrl } from '../../api/client'
import { usePlayerStore } from '../player/playerStore'
import { DiscoverView } from './DiscoverView'

function extractUrl(input: RequestInfo | URL): string {
  if (typeof input === 'string') return input
  if (typeof input === 'object' && input !== null && 'url' in input) {
    return String((input as { url: string }).url)
  }
  return String(input)
}

describe('DiscoverView', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    setApiBaseUrl('')
  })

  it('shows empty guidance when no enabled discover plugin exists', async () => {
    setApiBaseUrl('http://127.0.0.1:38070')
    vi.spyOn(globalThis, 'fetch').mockImplementation(async () => {
      return new Response(
        JSON.stringify({
          code: 0,
          msg: 'ok',
          data: {
            plugins: [
              {
                id: 'meta-only',
                name: '仅刮削插件',
                version: '0.1.0',
                description: '',
                author: '',
                entry: 'index.js',
                capabilities: ['metadata', 'lyrics'],
                domains: [],
                enabled: true,
                priority: 10,
                removable: true,
                config_schema: [],
                config_values: {},
              },
            ],
            report: { loaded: ['meta-only'], failed: [] },
          },
        }),
        { status: 200, headers: { 'Content-Type': 'application/json' } },
      )
    })

    const onOpenPlugins = vi.fn()
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    render(
      <QueryClientProvider client={qc}>
        <DiscoverView onOpenPlugins={onOpenPlugins} onNotify={vi.fn()} />
      </QueryClientProvider>,
    )

    expect(await screen.findByText('尚未启用支持「发现页」的插件')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: /前往插件管理/ }))
    expect(onOpenPlugins).toHaveBeenCalledTimes(1)
  })

  it('browses top lists, drills into detail, and falls back to local library playback on audition', async () => {
    setApiBaseUrl('http://127.0.0.1:38070')
    const playSpy = vi.fn()
    usePlayerStore.setState({ playFromList: playSpy })

    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input) => {
      const url = extractUrl(input)
      if (url.endsWith('/api/plugins')) {
        return new Response(
          JSON.stringify({
            code: 0,
            msg: 'ok',
            data: {
              plugins: [
                {
                  id: 'netease-cloud',
                  name: '网易云音乐',
                  version: '0.2.0',
                  description: '',
                  author: '',
                  entry: 'index.js',
                  capabilities: ['metadata', 'lyrics', 'discover'],
                  domains: ['interface.music.163.com'],
                  enabled: true,
                  priority: 10,
                  removable: true,
                  config_schema: [],
                  config_values: {},
                },
              ],
              report: { loaded: ['netease-cloud'], failed: [] },
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      if (url.endsWith('/api/plugins/discover/top-lists')) {
        return new Response(
          JSON.stringify({
            code: 0,
            msg: 'ok',
            data: {
              plugin_id: 'netease-cloud',
              groups: [
                {
                  title: '官方榜',
                  items: [
                    {
                      id: '19723756',
                      title: '飙升榜',
                      description: '云音乐飙升榜',
                      update_frequency: '每天更新',
                    },
                  ],
                },
              ],
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      if (url.endsWith('/api/plugins/discover/top-lists/detail')) {
        return new Response(
          JSON.stringify({
            code: 0,
            msg: 'ok',
            data: {
              id: '19723756',
              title: '飙升榜',
              has_more: false,
              tracks: [
                {
                  id: '186016',
                  title: '晴天',
                  artist: '周杰伦',
                  album: '叶惠美',
                  duration_seconds: 269,
                },
              ],
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      if (url.includes('/api/library/search')) {
        return new Response(
          JSON.stringify({
            code: 0,
            msg: 'ok',
            data: {
              total: 1,
              limit: 10,
              offset: 0,
              items: [
                {
                  id: 42,
                  title: '晴天',
                  artist: '周杰伦',
                  album: '叶惠美',
                  duration_seconds: 269,
                },
              ],
            },
          }),
          { status: 200, headers: { 'Content-Type': 'application/json' } },
        )
      }
      return new Response('not found', { status: 404 })
    })

    const onNotify = vi.fn()
    const qc = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    render(
      <QueryClientProvider client={qc}>
        <DiscoverView onOpenPlugins={vi.fn()} onNotify={onNotify} />
      </QueryClientProvider>,
    )

    const chartBtn = await screen.findByText('飙升榜')
    fireEvent.click(chartBtn)

    expect(await screen.findByText('晴天')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: /试听/ }))

    await vi.waitFor(() => {
      expect(playSpy).toHaveBeenCalledTimes(1)
    })
    expect(playSpy.mock.calls[0]?.[0]?.[0]?.id).toBe(42)
  })
})
