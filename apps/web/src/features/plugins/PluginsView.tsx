import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Download, Globe, Puzzle, Search } from 'lucide-react'
import { useState } from 'react'
import {
  createApiClient,
  type PluginTrack,
  unwrapApiData,
} from '../../api/client'

interface PluginsViewProps {
  onNotify: (msg: string) => void
}

/**
 * `rquickjs` 沙盒插件发现与「一键收入本地曲库」视图。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PluginsView({ onNotify }: PluginsViewProps) {
  const queryClient = useQueryClient()
  const [query, setQuery] = useState('')
  const [selectedPlugin, setSelectedPlugin] = useState<string>('')
  const [results, setResults] = useState<PluginTrack[]>([])

  const { data: pluginList } = useQuery({
    queryKey: ['plugins-list'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/plugins')
      return unwrapApiData(resp)
    },
  })

  const searchMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/search', {
        body: {
          plugin_id: selectedPlugin || null,
          query: query.trim(),
          limit: 30,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      const tracks = data.tracks ?? []
      setResults(tracks)
      if (tracks.length === 0) {
        onNotify('未在插件音源中搜索到匹配曲目')
      }
    },
    onError: (err) => {
      onNotify(
        `插件搜歌失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const importMutation = useMutation({
    mutationFn: async (track: PluginTrack) => {
      const pluginId = track.plugin_id ?? selectedPlugin
      if (!pluginId) {
        throw new Error('缺少音源插件 ID')
      }
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/import', {
        body: {
          plugin_id: pluginId,
          track,
          preferred_quality: 'highest',
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      onNotify(
        `✓ 已收入本地曲库：${res.song.title}（封面：${res.embedded_cover ? '已内嵌' : '无'}，歌词：${res.embedded_lyrics ? '已内嵌' : '无'}）`,
      )
    },
    onError: (err) => {
      onNotify(
        `一键入库失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const plugins = pluginList?.plugins ?? []

  return (
    <section className="flex-1 overflow-y-auto p-4 md:p-5">
      <div className="mx-auto w-full max-w-[1040px] space-y-4">
        {/* Loaded Plugins Summary */}
        <div
          className="rounded-[10px] border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-2 flex items-center gap-2 font-semibold">
            <Puzzle
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>已加载 rquickjs 沙盒插件 ({plugins.length})</span>
          </div>
          {plugins.length === 0 ? (
            <p className="text-xs" style={{ color: 'var(--text-secondary)' }}>
              当前未启用或未加载插件。在{' '}
              <code className="font-mono-num">config.toml</code> 设置{' '}
              <code className="font-mono-num">[plugins] enabled = true</code>{' '}
              并将单目录插件放入{' '}
              <code className="font-mono-num">plugins/&lt;id&gt;/</code>{' '}
              即可启用。
            </p>
          ) : (
            <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
              {plugins.map((p) => (
                <div
                  key={p.id}
                  className="rounded-lg border p-3"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex items-center justify-between">
                    <span className="font-medium">{p.name}</span>
                    <span
                      className="font-mono-num text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      v{p.version}
                    </span>
                  </div>
                  <p
                    className="mt-1 text-xs"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {p.description || p.id}
                  </p>
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {p.allowed_domains.map((domain) => (
                      <span
                        key={domain}
                        className="font-mono-num inline-flex items-center gap-1 rounded border px-1.5 py-0.5 text-[10.5px]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <Globe className="h-2.5 w-2.5" />
                        {domain}
                      </span>
                    ))}
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>

        {/* Search & One-Click Import */}
        <div
          className="rounded-[10px] border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault()
              if (query.trim()) searchMutation.mutate()
            }}
            className="flex flex-wrap items-center gap-2"
          >
            <select
              value={selectedPlugin}
              onChange={(e) => setSelectedPlugin(e.target.value)}
              className="h-8 rounded-md border px-2 text-xs"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="">聚合所有音源插件</option>
              {plugins.map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
            </select>
            <div className="relative flex min-w-[200px] flex-1 items-center">
              <Search
                className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
                style={{ color: 'var(--text-muted)' }}
              />
              <input
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="输入歌名或艺人，通过已加载 source 插件搜索…"
                className="h-8 w-full rounded-md border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
            <button
              type="submit"
              disabled={searchMutation.isPending || !query.trim()}
              className="h-8 rounded-md px-3.5 text-xs font-medium disabled:opacity-50"
              style={{
                background: 'var(--text-primary)',
                color: 'var(--bg-surface)',
              }}
            >
              {searchMutation.isPending ? '搜索中…' : '插件搜歌'}
            </button>
          </form>

          <div className="mt-3 space-y-2">
            {results.map((track) => (
              <div
                key={`${track.plugin_id ?? 'p'}-${track.id}`}
                className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2.5"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="min-w-0">
                  <div className="truncate font-medium">{track.title}</div>
                  <div
                    className="truncate text-xs"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {track.artist || '未知艺人'}
                    {track.album ? ` · ${track.album}` : ''}
                    {track.plugin_id ? ` · 来源 ${track.plugin_id}` : ''}
                  </div>
                </div>
                <button
                  type="button"
                  disabled={importMutation.isPending}
                  onClick={() => importMutation.mutate(track)}
                  className="inline-flex shrink-0 items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium"
                  style={{
                    background: 'var(--accent-primary)',
                    color: '#fff',
                  }}
                >
                  <Download className="h-3.5 w-3.5" />
                  <span>一键收入本地曲库</span>
                </button>
              </div>
            ))}
          </div>
        </div>
      </div>
    </section>
  )
}
