import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  Download,
  Globe,
  KeyRound,
  Puzzle,
  RefreshCw,
  Search,
  Settings2,
  Trash2,
  Upload,
} from 'lucide-react'
import { useRef, useState } from 'react'
import {
  createApiClient,
  installPluginZip,
  type PluginCapability,
  type PluginSummary,
  type PluginTrack,
  unwrapApiData,
} from '../../api/client'
import { getErrorMessage } from '../../lib/format'
import { PluginConfigModal } from './PluginConfigModal'

interface PluginsViewProps {
  onNotify: (msg: string) => void
}

const CAPABILITY_LABELS: Record<PluginCapability, string> = {
  metadata: '元数据/封面',
  lyrics: '歌词',
  source: '音源',
  playlist_import: '歌单导入',
  scrobbler: 'Scrobbler',
}

/**
 * `rquickjs` 沙盒插件管理、`.zip` 安装与热重载、动态凭据表单与「一键收入本地曲库」视图。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PluginsView({ onNotify }: PluginsViewProps) {
  const queryClient = useQueryClient()
  const zipInputRef = useRef<HTMLInputElement | null>(null)
  const [query, setQuery] = useState('')
  const [selectedPlugin, setSelectedPlugin] = useState<string>('')
  const [results, setResults] = useState<PluginTrack[]>([])
  const [configTarget, setConfigTarget] = useState<PluginSummary | null>(null)

  const { data: pluginList, isFetching } = useQuery({
    queryKey: ['plugins-list'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/plugins')
      return unwrapApiData(resp)
    },
  })

  const reloadMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/reload')
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      queryClient.setQueryData(['plugins-list'], data)
      const failNote =
        data.report.failed.length > 0
          ? `，${data.report.failed.length} 个加载失败`
          : ''
      onNotify(`✓ 插件热重载完成：已加载 ${data.plugins.length} 个${failNote}`)
    },
    onError: (err) => {
      onNotify(`插件热重载失败：${getErrorMessage(err)}`)
    },
  })

  const installMutation = useMutation({
    mutationFn: async (file: File) => installPluginZip(file),
    onSuccess: (installed) => {
      void queryClient.invalidateQueries({ queryKey: ['plugins-list'] })
      onNotify(`✓ 已安装并加载插件：${installed.name} (v${installed.version})`)
    },
    onError: (err) => {
      onNotify(`安装插件失败：${getErrorMessage(err)}`)
    },
  })

  const updateStateMutation = useMutation({
    mutationFn: async (payload: {
      id: string
      enabled?: boolean
      priority?: number
    }) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/plugins/{id}/state', {
        params: { path: { id: payload.id } },
        body: {
          enabled: payload.enabled,
          priority: payload.priority,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['plugins-list'] })
    },
    onError: (err) => {
      onNotify(`更新插件状态失败：${getErrorMessage(err)}`)
    },
  })

  const uninstallMutation = useMutation({
    mutationFn: async (pluginId: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/plugins/{id}', {
        params: { path: { id: pluginId } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['plugins-list'] })
      onNotify(`✓ 已卸载插件：${res.plugin_id}`)
    },
    onError: (err) => {
      onNotify(`卸载插件失败：${getErrorMessage(err)}`)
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
      onNotify(`插件搜歌失败：${getErrorMessage(err)}`)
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
      onNotify(`一键入库失败：${getErrorMessage(err)}`)
    },
  })

  const plugins = pluginList?.plugins ?? []
  const failedLoads = pluginList?.report.failed ?? []
  const enabledSourcePlugins = plugins.filter(
    (p) => p.enabled !== false && p.capabilities.includes('source'),
  )

  const handleMovePriority = (index: number, delta: -1 | 1) => {
    const targetIdx = index + delta
    if (targetIdx < 0 || targetIdx >= plugins.length) return
    const current = plugins[index]
    const neighbor = plugins[targetIdx]
    if (!current || !neighbor) return

    const baseCur = current.priority ?? 100
    const baseNbr = neighbor.priority ?? 100
    const nextPriority = baseCur === baseNbr ? baseNbr + delta * 10 : baseNbr
    const swapPriority = baseCur === baseNbr ? baseCur - delta * 10 : baseCur

    updateStateMutation.mutate({ id: current.id, priority: nextPriority })
    updateStateMutation.mutate({ id: neighbor.id, priority: swapPriority })
  }

  return (
    <section className="flex-1 overflow-y-auto p-4 md:p-5">
      <div className="mx-auto w-full max-w-[1040px] space-y-4">
        {/* Loaded Plugins Manager */}
        <div
          className="rounded-[10px] border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 font-semibold">
              <Puzzle
                className="h-4 w-4"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>已加载 rquickjs 沙盒插件 ({plugins.length})</span>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <input
                ref={zipInputRef}
                type="file"
                accept=".zip,application/zip"
                className="hidden"
                aria-label="选择插件 ZIP 安装包"
                onChange={(e) => {
                  const file = e.target.files?.[0]
                  e.target.value = ''
                  if (file) installMutation.mutate(file)
                }}
              />
              <button
                type="button"
                disabled={installMutation.isPending}
                onClick={() => zipInputRef.current?.click()}
                className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Upload className="h-3.5 w-3.5" />
                {installMutation.isPending ? '安装中…' : '安装插件 (.zip)'}
              </button>
              <button
                type="button"
                disabled={reloadMutation.isPending || isFetching}
                onClick={() => reloadMutation.mutate()}
                className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <RefreshCw
                  className={`h-3.5 w-3.5 ${reloadMutation.isPending ? 'animate-spin' : ''}`}
                />
                热重载
              </button>
            </div>
          </div>

          {failedLoads.length > 0 && (
            <div
              className="mb-3 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'rgba(245, 158, 11, 0.1)',
                borderColor: 'rgba(245, 158, 11, 0.35)',
                color: '#d97706',
              }}
            >
              <div className="mb-1 flex items-center gap-1.5 font-medium">
                <AlertTriangle className="h-3.5 w-3.5" />
                <span>{failedLoads.length} 个插件目录加载失败</span>
              </div>
              <ul className="space-y-0.5 text-[11px] opacity-90">
                {failedLoads.map(([path, errMsg]) => (
                  <li key={path} className="truncate">
                    <span className="font-mono-num">{path}</span>：{errMsg}
                  </li>
                ))}
              </ul>
            </div>
          )}

          {plugins.length === 0 ? (
            <p className="text-xs" style={{ color: 'var(--text-secondary)' }}>
              当前未启用或未加载插件。可直接点击右上角「安装插件 (.zip)」，或在{' '}
              <code className="font-mono-num">config.toml</code> 设置{' '}
              <code className="font-mono-num">[plugins] enabled = true</code>{' '}
              并将单目录插件放入{' '}
              <code className="font-mono-num">plugins/&lt;id&gt;/</code>{' '}
              后热重载。
            </p>
          ) : (
            <div className="grid grid-cols-1 gap-2.5 md:grid-cols-2">
              {plugins.map((p, index) => {
                const isEnabled = p.enabled !== false
                const hasConfig = (p.config_schema?.length ?? 0) > 0
                const hasSecrets = (p.configured_secret_keys?.length ?? 0) > 0
                return (
                  <div
                    key={p.id}
                    className={`rounded-lg border p-3 transition ${isEnabled ? '' : 'opacity-65'}`}
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <div className="flex items-start justify-between gap-2">
                      <div className="min-w-0">
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span className="truncate font-medium">{p.name}</span>
                          <span
                            className="font-mono-num text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            v{p.version}
                          </span>
                          <span
                            className="font-mono-num rounded px-1.5 py-0.5 text-[10px]"
                            style={{
                              background: 'var(--bg-surface)',
                              color: 'var(--text-muted)',
                            }}
                            title="聚合优先级（越小越靠前）"
                          >
                            #{index + 1} · P{p.priority ?? 100}
                          </span>
                        </div>
                        <p
                          className="mt-1 line-clamp-2 text-xs"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {p.description || p.id}
                        </p>
                      </div>

                      <label className="inline-flex shrink-0 cursor-pointer items-center gap-1.5 text-[11px]">
                        <input
                          type="checkbox"
                          aria-label={`启用插件 ${p.name}`}
                          checked={isEnabled}
                          disabled={updateStateMutation.isPending}
                          onChange={(e) =>
                            updateStateMutation.mutate({
                              id: p.id,
                              enabled: e.target.checked,
                            })
                          }
                          className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
                        />
                        <span style={{ color: 'var(--text-secondary)' }}>
                          {isEnabled ? '已启用' : '已停用'}
                        </span>
                      </label>
                    </div>

                    {/* Capabilities */}
                    <div className="mt-2 flex flex-wrap items-center gap-1">
                      {p.capabilities.map((cap) => (
                        <span
                          key={cap}
                          className="rounded px-1.5 py-0.5 text-[10.5px] font-medium"
                          style={{
                            background: 'var(--accent-soft)',
                            color: 'var(--accent-primary)',
                          }}
                        >
                          {CAPABILITY_LABELS[cap] ?? cap}
                        </span>
                      ))}
                      {hasSecrets && (
                        <span
                          className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            background: 'rgba(16, 185, 129, 0.12)',
                            color: '#10b981',
                          }}
                        >
                          <KeyRound className="h-2.5 w-2.5" />
                          已配凭据
                        </span>
                      )}
                    </div>

                    {/* Domains */}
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

                    {/* Actions bar */}
                    <div
                      className="mt-2.5 flex items-center justify-between gap-2 border-t pt-2"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          disabled={
                            index === 0 || updateStateMutation.isPending
                          }
                          onClick={() => handleMovePriority(index, -1)}
                          title="提高聚合优先级"
                          aria-label={`提高 ${p.name} 优先级`}
                          className="rounded p-1 hover:bg-[var(--bg-hover)] disabled:opacity-35"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <ArrowUp className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={
                            index === plugins.length - 1 ||
                            updateStateMutation.isPending
                          }
                          onClick={() => handleMovePriority(index, 1)}
                          title="降低聚合优先级"
                          aria-label={`降低 ${p.name} 优先级`}
                          className="rounded p-1 hover:bg-[var(--bg-hover)] disabled:opacity-35"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <ArrowDown className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      <div className="flex items-center gap-1.5">
                        {hasConfig && (
                          <button
                            type="button"
                            onClick={() => setConfigTarget(p)}
                            className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] font-medium hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-primary)',
                            }}
                          >
                            <Settings2 className="h-3 w-3" />
                            配置
                          </button>
                        )}
                        {p.removable && (
                          <button
                            type="button"
                            disabled={uninstallMutation.isPending}
                            onClick={() => {
                              if (
                                window.confirm(
                                  `确认卸载插件「${p.name}」并清理其本地配置与缓存？`,
                                )
                              ) {
                                uninstallMutation.mutate(p.id)
                              }
                            }}
                            aria-label={`卸载插件 ${p.name}`}
                            className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] hover:bg-red-500/10 hover:text-red-500 disabled:opacity-40"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Trash2 className="h-3 w-3" />
                            卸载
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                )
              })}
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
              <option value="">聚合所有已启用音源插件</option>
              {enabledSourcePlugins.map((p) => (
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
                  一键收入本地曲库
                </button>
              </div>
            ))}
          </div>
        </div>
      </div>

      <PluginConfigModal
        plugin={configTarget}
        onClose={() => setConfigTarget(null)}
        onNotify={onNotify}
      />
    </section>
  )
}
