import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  ArrowDown,
  ArrowUp,
  ArrowUpToLine,
  Globe,
  KeyRound,
  Puzzle,
  RefreshCw,
  Search,
  Settings2,
  Trash2,
  Upload,
} from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import {
  createApiClient,
  installPluginZip,
  type PluginCapability,
  type PluginSummary,
  unwrapApiData,
} from '../../api/client'
import { getErrorMessage } from '../../lib/format'
import { PluginConfigModal } from './PluginConfigModal'
import { PluginSearchModal } from './PluginSearchModal'
import { sortPluginsByPriority } from './scrapePrefs'

interface PluginsViewProps {
  onNotify: (msg: string) => void
}

const CAPABILITY_LABELS: Record<PluginCapability, string> = {
  metadata: '元数据/封面',
  lyrics: '歌词',
  source: '音源',
  playlist_import: '歌单导入',
  scrobbler: 'Scrobbler',
  discover: '发现页',
}

/**
 * `rquickjs` 沙盒插件管理页：支持 `.zip` 安装与热重载、顺位优先级编排、动态凭据表单，
 * 并通过居中弹窗唤起「插件试搜工作台」，保持主视图清爽不堆叠。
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
  const [configTarget, setConfigTarget] = useState<PluginSummary | null>(null)
  const [searchModalOpen, setSearchModalOpen] = useState(false)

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

  const reorderMutation = useMutation({
    mutationFn: async (orderedIds: { id: string; nextPriority: number }[]) => {
      const api = createApiClient()
      await Promise.all(
        orderedIds.map(async ({ id, nextPriority }) => {
          const resp = await api.PUT('/api/plugins/{id}/state', {
            params: { path: { id } },
            body: { priority: nextPriority },
          })
          return unwrapApiData(resp)
        }),
      )
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['plugins-list'] })
    },
    onError: (err) => {
      onNotify(`调整插件优先级失败：${getErrorMessage(err)}`)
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

  const plugins = useMemo(
    () => sortPluginsByPriority(pluginList?.plugins ?? []),
    [pluginList?.plugins],
  )
  const failedLoads = pluginList?.report.failed ?? []

  // 将调整后的顺序统一规范化为 10, 20, 30...，避免默认同为 100 时互相挤压乱序
  const commitReorder = (nextOrder: PluginSummary[]) => {
    const patches = nextOrder
      .map((item, idx) => ({
        id: item.id,
        prevPriority: item.priority ?? 100,
        nextPriority: (idx + 1) * 10,
      }))
      .filter((entry) => entry.prevPriority !== entry.nextPriority)
      .map(({ id, nextPriority }) => ({ id, nextPriority }))

    if (patches.length === 0) return
    reorderMutation.mutate(patches)
  }

  const handleMovePriority = (index: number, delta: -1 | 1) => {
    const targetIdx = index + delta
    if (targetIdx < 0 || targetIdx >= plugins.length) return
    const nextOrder = [...plugins]
    const [moved] = nextOrder.splice(index, 1)
    if (!moved) return
    nextOrder.splice(targetIdx, 0, moved)
    commitReorder(nextOrder)
  }

  const handlePinToTop = (index: number) => {
    if (index <= 0 || index >= plugins.length) return
    const nextOrder = [...plugins]
    const [moved] = nextOrder.splice(index, 1)
    if (!moved) return
    nextOrder.unshift(moved)
    commitReorder(nextOrder)
  }

  const stateBusy = updateStateMutation.isPending || reorderMutation.isPending

  return (
    <section className="flex-1 overflow-y-auto p-4 md:p-5">
      <div className="mx-auto w-full max-w-[1040px] space-y-4">
        <div
          className="rounded-[10px] border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div>
              <div className="flex items-center gap-2 font-semibold">
                <Puzzle
                  className="h-4 w-4"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>已加载 rquickjs 沙盒插件 ({plugins.length})</span>
              </div>
              <p
                className="mt-0.5 text-[11.5px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                按顺位从高到低（#1 → #{Math.max(plugins.length, 1)}
                ）参与多源聚合排序与跨源歌词回落；点右侧按钮可弹窗试搜并预览封面与逐字歌词
              </p>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button
                type="button"
                onClick={() => setSearchModalOpen(true)}
                disabled={plugins.length === 0}
                className="inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium transition hover:opacity-90 disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                <Search className="h-3.5 w-3.5" />
                试搜测试
              </button>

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
                  className={`h-3.5 w-3.5 ${reloadMutation.isPending || isFetching ? 'animate-spin' : ''}`}
                />
                热重载
              </button>
            </div>
          </div>

          {failedLoads.length > 0 && (
            <div
              className="mb-3 space-y-1 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'rgba(245, 158, 11, 0.08)',
                borderColor: 'rgba(245, 158, 11, 0.35)',
                color: 'var(--text-primary)',
              }}
            >
              <div className="flex items-center gap-1.5 font-medium">
                <AlertTriangle className="h-3.5 w-3.5 text-amber-500" />
                <span>以下插件包加载失败（已自动隔离）：</span>
              </div>
              {failedLoads.map(([path, errMsg]) => (
                <div
                  key={`${path}-${errMsg}`}
                  className="font-mono-num truncate text-[11px]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  {path} — {errMsg}
                </div>
              ))}
            </div>
          )}

          {plugins.length === 0 ? (
            <p className="text-xs" style={{ color: 'var(--text-secondary)' }}>
              当前尚未加载任何插件。请点击右上角「安装插件 (.zip)」上传符合
              manifest.json + index.js 规范的插件包，或在 config.toml 中开启{' '}
              <code>[plugins] enabled = true</code> 后点击「热重载」。
            </p>
          ) : (
            <div className="grid gap-3 sm:grid-cols-2">
              {plugins.map((p, index) => {
                const isEnabled = p.enabled !== false
                const hasConfig = (p.config_schema?.length ?? 0) > 0
                const hasSecrets = (p.configured_secret_keys?.length ?? 0) > 0
                return (
                  <div
                    key={p.id}
                    className="flex flex-col justify-between rounded-lg border p-3 transition-opacity"
                    style={{
                      background: 'var(--bg-elevated)',
                      borderColor: 'var(--border-subtle)',
                      opacity: isEnabled ? 1 : 0.65,
                    }}
                  >
                    <div>
                      <div className="flex items-start justify-between gap-2">
                        <div className="min-w-0">
                          <div className="flex items-center gap-1.5">
                            <span
                              className="font-mono-num shrink-0 rounded px-1.5 py-0.5 text-[10.5px] font-semibold"
                              style={{
                                background:
                                  index === 0
                                    ? 'var(--accent-primary)'
                                    : 'var(--bg-surface)',
                                color:
                                  index === 0
                                    ? '#fff'
                                    : 'var(--text-secondary)',
                              }}
                              title={`当前优先级顺位第 ${index + 1}（权重值 ${p.priority ?? 100}，越小越优先）`}
                            >
                              #{index + 1}
                            </span>
                            <span className="truncate font-medium">
                              {p.name}
                            </span>
                            <span
                              className="font-mono-num shrink-0 text-[11px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              v{p.version}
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
                            disabled={stateBusy}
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
                    </div>

                    {/* Actions bar */}
                    <div
                      className="mt-2.5 flex items-center justify-between gap-2 border-t pt-2"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <div className="flex items-center gap-1">
                        <button
                          type="button"
                          disabled={index === 0 || stateBusy}
                          onClick={() => handlePinToTop(index)}
                          title="置顶为最高优先级 (#1)"
                          aria-label={`置顶 ${p.name}`}
                          className="rounded p-1 hover:bg-[var(--bg-hover)] disabled:opacity-35"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <ArrowUpToLine className="h-3.5 w-3.5" />
                        </button>
                        <button
                          type="button"
                          disabled={index === 0 || stateBusy}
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
                          disabled={index === plugins.length - 1 || stateBusy}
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
      </div>

      <PluginSearchModal
        open={searchModalOpen}
        orderedPlugins={plugins}
        onClose={() => setSearchModalOpen(false)}
        onNotify={onNotify}
      />

      <PluginConfigModal
        plugin={configTarget}
        onClose={() => setConfigTarget(null)}
        onNotify={onNotify}
      />
    </section>
  )
}
