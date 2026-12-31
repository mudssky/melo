import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Folder,
  FolderOpen,
  FolderPlus,
  Lock,
  RefreshCw,
  ShieldCheck,
  Square,
  Trash2,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  createApiClient,
  isTauriDesktop,
  type LibraryRootRecord,
  unwrapApiData,
} from '../../api/client'
import { pickDesktopMusicFolder } from '../../desktop/bridge'
import { formatScanDuration, ScanProgressBanner } from './ScanProgressBanner'
import { ServerDirBrowser } from './ServerDirBrowser'

interface LibraryRootsPanelProps {
  onNotify: (msg: string) => void
  onClose?: () => void
  compact?: boolean
}

/**
 * 曲库根目录管理与后台增量扫描控制面板：
 * - 展示所有已注册曲库根目录（路径、曲目数、只读保护开关、最近扫描统计与告警）
 * - 支持手动输入路径 + 「浏览服务器目录」可视化点选
 * - 支持全库/单目录后台增量扫描、强制全量重扫、取消任务与实时进度条
 * - 展示单曲容错失败详情与掉盘防误删保护告警
 *
 * # 参数
 * - `onNotify`：Toast 通知回调
 * - `onClose`：可选关闭按钮回调（内联展开模式用）
 * - `compact`：是否紧凑模式
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LibraryRootsPanel({
  onNotify,
  onClose,
  compact = false,
}: LibraryRootsPanelProps) {
  const queryClient = useQueryClient()
  const [newPath, setNewPath] = useState('')
  const [newName, setNewName] = useState('')
  const [newReadOnly, setNewReadOnly] = useState(true)
  const [browserOpen, setBrowserOpen] = useState(false)
  const wasRunningRef = useRef(false)

  const { data: rootsData, isLoading: rootsLoading } = useQuery({
    queryKey: ['library-roots'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/roots')
      return unwrapApiData(resp)
    },
  })

  const { data: scanStatus } = useQuery({
    queryKey: ['library-scan-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/scan/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1000 : false),
  })

  // 当扫描从运行中变为结束时，自动刷新歌曲列表、统计和根目录摘要
  useEffect(() => {
    const isRunning = Boolean(scanStatus?.running)
    if (wasRunningRef.current && !isRunning) {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      const job = scanStatus?.job
      if (job) {
        if (job.status === 'completed') {
          onNotify(
            `✓ 扫描完成：新增 ${job.added_count}、更新 ${job.updated_count}、跳过 ${job.skipped_count}、清理 ${job.pruned_count}`,
          )
        } else if (job.status === 'cancelled') {
          onNotify('已取消本次曲库扫描')
        }
      }
    }
    wasRunningRef.current = isRunning
  }, [scanStatus, queryClient, onNotify])

  const addRootMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/roots', {
        body: {
          path: newPath.trim(),
          name: newName.trim() || null,
          read_only: newReadOnly,
          enabled: true,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (created) => {
      setNewPath('')
      setNewName('')
      setBrowserOpen(false)
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      onNotify(`✓ 已添加曲库目录：${created.name ?? created.path}`)
    },
    onError: (err) => {
      onNotify(`添加失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const toggleReadOnlyMutation = useMutation({
    mutationFn: async (root: LibraryRootRecord) => {
      const api = createApiClient()
      const resp = await api.PATCH('/api/library/roots/{id}', {
        params: { path: { id: root.id } },
        body: { read_only: !root.read_only },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      onNotify(
        updated.read_only
          ? `已开启只读保护：${updated.path}`
          : `已允许标签写回：${updated.path}`,
      )
    },
  })

  const updateAutoScrapeMutation = useMutation({
    mutationFn: async (input: {
      id: number
      auto_scrape_enabled?: boolean
      auto_scrape_only_new?: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.PATCH('/api/library/roots/{id}', {
        params: { path: { id: input.id } },
        body: {
          auto_scrape_enabled: input.auto_scrape_enabled,
          auto_scrape_only_new: input.auto_scrape_only_new,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      void queryClient.invalidateQueries({ queryKey: ['jobloom-summary'] })
      if (!updated.auto_scrape_enabled) {
        onNotify(`已关闭目录自动刮削：${updated.name ?? updated.path}`)
      } else if (updated.auto_scrape_imported_after) {
        onNotify(
          `✓ 已开启自动刮削（仅对新入库曲目生效，不触碰老歌）：${updated.name ?? updated.path}`,
        )
      } else {
        onNotify(
          `✓ 已开启自动刮削（含该目录历史待补全曲目）：${updated.name ?? updated.path}`,
        )
      }
    },
    onError: (err) => {
      onNotify(
        `更新自动刮削策略失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const deleteRootMutation = useMutation({
    mutationFn: async ({
      id,
      pruneSongs,
    }: {
      id: number
      pruneSongs: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/library/roots/{id}', {
        params: {
          path: { id },
          query: { prune_songs: pruneSongs },
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
      onNotify(
        res.pruned_songs > 0
          ? `已移除目录并清理 ${res.pruned_songs} 条索引（原文件未改动）`
          : '已移除曲库目录登记（保留现有索引）',
      )
    },
  })

  const startScanMutation = useMutation({
    mutationFn: async (opts: {
      rootId?: number
      mode: 'incremental' | 'full'
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/scan/start', {
        body: {
          root_id: opts.rootId ?? null,
          mode: opts.mode,
          prune_missing: true,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['library-scan-status'] })
      onNotify('后台曲库扫描已启动')
    },
    onError: (err) => {
      onNotify(
        `启动扫描失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const cancelScanMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/scan/cancel')
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['library-scan-status'] })
    },
  })

  const roots = rootsData?.items ?? []
  const job = scanStatus?.job ?? null
  const isRunning = Boolean(scanStatus?.running)

  return (
    <div
      className={compact ? 'border-b px-4 py-3' : 'rounded-[10px] border p-4'}
      style={{
        background: compact ? 'var(--bg-elevated)' : 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* Header */}
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          <FolderOpen
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span className="text-xs font-semibold">曲库目录与后台增量扫描</span>
          <span
            className="font-mono-num rounded-full border px-2 py-0.5 text-[10px]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            {roots.length} 个目录
          </span>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            disabled={
              isRunning || roots.length === 0 || startScanMutation.isPending
            }
            onClick={() => startScanMutation.mutate({ mode: 'incremental' })}
            className="inline-flex h-7 items-center gap-1 rounded-md px-2.5 text-[11px] font-medium transition disabled:opacity-45"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            <RefreshCw
              className={`h-3 w-3 ${isRunning ? 'animate-spin' : ''}`}
            />
            <span>增量扫描全部</span>
          </button>
          <button
            type="button"
            disabled={
              isRunning || roots.length === 0 || startScanMutation.isPending
            }
            onClick={() => startScanMutation.mutate({ mode: 'full' })}
            className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] transition hover:bg-[var(--bg-hover)] disabled:opacity-45"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <span>全量重扫</span>
          </button>
          {isRunning && (
            <button
              type="button"
              onClick={() => cancelScanMutation.mutate()}
              className="inline-flex h-7 items-center gap-1 rounded-md border border-red-400/40 bg-red-500/10 px-2.5 text-[11px] text-red-500"
            >
              <Square className="h-3 w-3" />
              <span>取消</span>
            </button>
          )}
          {onClose && (
            <button
              type="button"
              onClick={onClose}
              className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-muted)' }}
              aria-label="收起曲库管理面板"
            >
              <X className="h-3.5 w-3.5" />
            </button>
          )}
        </div>
      </div>

      {job && <ScanProgressBanner job={job} isRunning={isRunning} />}

      {/* Registered Roots List */}
      <div className="mb-3 space-y-1.5">
        {rootsLoading ? (
          <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
            正在读取已登记目录…
          </div>
        ) : roots.length === 0 ? (
          <div
            className="rounded-lg border border-dashed px-3 py-2.5 text-xs"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            尚未登记任何曲库目录。在下方输入绝对路径或点击「浏览服务器目录」添加（例如{' '}
            <code>/mnt/data/MusicLibrary</code>）。
          </div>
        ) : (
          roots.map((root) => (
            <div
              key={root.id}
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-1.5">
                  <span className="font-medium">{root.name ?? root.path}</span>
                  {root.read_only && (
                    <span
                      className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px]"
                      style={{
                        background: 'var(--signal-exclusive-soft)',
                        color: 'var(--signal-exclusive)',
                      }}
                    >
                      <Lock className="h-2.5 w-2.5" />
                      只读保护
                    </span>
                  )}
                  {root.from_config && (
                    <span
                      className="rounded border px-1.5 py-0.5 text-[10px]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-muted)',
                      }}
                    >
                      config.toml
                    </span>
                  )}
                  {root.auto_scrape_enabled && (
                    <span
                      className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                      style={{
                        background: 'var(--accent-soft)',
                        color: 'var(--accent-primary)',
                      }}
                    >
                      {root.auto_scrape_imported_after
                        ? '自动刮削 · 仅新入库'
                        : '自动刮削 · 全目录'}
                    </span>
                  )}
                </div>
                <div
                  className="mt-0.5 truncate font-mono text-[11px]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  {root.path}
                </div>
                <div
                  className="font-mono-num mt-0.5 text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {root.song_count} 首曲目 · 上次扫描：
                  {root.last_scanned_at
                    ? `${formatScanDuration(root.last_scan_duration_ms)} (+${root.last_scan_added}/↻${root.last_scan_updated}/⏭${root.last_scan_skipped})`
                    : '尚未扫描'}
                  {root.last_scan_error_summary
                    ? ` · ⚠ ${root.last_scan_error_summary}`
                    : ''}
                </div>
              </div>

              <div className="flex shrink-0 items-center gap-1">
                <button
                  type="button"
                  disabled={isRunning}
                  onClick={() =>
                    startScanMutation.mutate({
                      rootId: root.id,
                      mode: 'incremental',
                    })
                  }
                  className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-45"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                >
                  扫描
                </button>
                <button
                  type="button"
                  disabled={updateAutoScrapeMutation.isPending}
                  onClick={() =>
                    updateAutoScrapeMutation.mutate({
                      id: root.id,
                      auto_scrape_enabled: !root.auto_scrape_enabled,
                      // 首次开启默认「仅对新入库生效」，防止误动已整理历史老歌
                      auto_scrape_only_new: !root.auto_scrape_enabled
                        ? true
                        : undefined,
                    })
                  }
                  className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-45"
                  style={{
                    borderColor: root.auto_scrape_enabled
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    background: root.auto_scrape_enabled
                      ? 'var(--accent-soft)'
                      : undefined,
                    color: root.auto_scrape_enabled
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                  }}
                  title="开启或关闭该目录的持续自动刮削（高置信度补缺、低置信度进待复核）"
                >
                  {root.auto_scrape_enabled ? '关闭自动刮削' : '自动刮削'}
                </button>
                {root.auto_scrape_enabled && (
                  <button
                    type="button"
                    disabled={updateAutoScrapeMutation.isPending}
                    onClick={() =>
                      updateAutoScrapeMutation.mutate({
                        id: root.id,
                        auto_scrape_only_new: !root.auto_scrape_imported_after,
                      })
                    }
                    className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-45"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-secondary)',
                    }}
                    title="切换仅刮削开启后新入库曲目，或覆盖该目录全部历史缺字段曲目"
                  >
                    {root.auto_scrape_imported_after
                      ? '含历史老歌'
                      : '仅新入库'}
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => toggleReadOnlyMutation.mutate(root)}
                  className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-secondary)',
                  }}
                  title="切换该目录的音频标签写回只读保护"
                >
                  {root.read_only ? '解锁写回' : '设只读'}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const prune = window.confirm(
                      `移除曲库目录「${root.path}」时，是否同时从数据库清理其下 ${root.song_count} 条歌曲索引？（放心：绝不会删除磁盘原文件）\n\n点击「确定」清理索引，点击「取消」仅移除目录登记。`,
                    )
                    deleteRootMutation.mutate({
                      id: root.id,
                      pruneSongs: prune,
                    })
                  }}
                  className="rounded border p-1 text-[11px] hover:border-red-400/50 hover:text-red-500"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                  aria-label={`移除目录 ${root.path}`}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          ))
        )}
      </div>

      {/* Add New Library Root Form */}
      <form
        onSubmit={(e) => {
          e.preventDefault()
          if (newPath.trim()) addRootMutation.mutate()
        }}
        className="flex flex-wrap items-center gap-2"
      >
        <input
          type="text"
          value={newPath}
          onChange={(e) => setNewPath(e.target.value)}
          placeholder="服务端曲库绝对路径（如 /mnt/data/MusicLibrary）"
          className="h-8 min-w-[220px] flex-1 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        <input
          type="text"
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          placeholder="备注名（可选）"
          className="h-8 w-32 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        <label
          className="inline-flex h-8 cursor-pointer items-center gap-1.5 rounded-md border px-2.5 text-xs select-none"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <input
            type="checkbox"
            checked={newReadOnly}
            onChange={(e) => setNewReadOnly(e.target.checked)}
          />
          <ShieldCheck className="h-3.5 w-3.5" />
          <span>只读</span>
        </label>
        {isTauriDesktop() && (
          <button
            type="button"
            onClick={() => {
              void pickDesktopMusicFolder()
                .then((picked) => {
                  if (picked) {
                    setNewPath(picked)
                    onNotify(`已选择本机目录：${picked}`)
                  }
                })
                .catch((err) => {
                  onNotify(
                    `选择目录失败：${err instanceof Error ? err.message : String(err)}`,
                  )
                })
            }}
            className="inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <FolderOpen className="h-3.5 w-3.5" />
            <span>选择本机目录</span>
          </button>
        )}
        <button
          type="button"
          onClick={() => setBrowserOpen((prev) => !prev)}
          className="inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <Folder className="h-3.5 w-3.5" />
          <span>浏览服务器目录</span>
        </button>
        <button
          type="submit"
          disabled={!newPath.trim() || addRootMutation.isPending}
          className="inline-flex h-8 items-center gap-1 rounded-md px-3 text-xs font-medium disabled:opacity-45"
          style={{
            background: 'var(--accent-primary)',
            color: '#fff',
          }}
        >
          <FolderPlus className="h-3.5 w-3.5" />
          <span>添加目录</span>
        </button>
      </form>

      {browserOpen && (
        <ServerDirBrowser
          onSelectPath={(selected) => {
            setNewPath(selected)
            setBrowserOpen(false)
          }}
        />
      )}
    </div>
  )
}
