import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  ArrowUp,
  Folder,
  FolderOpen,
  FolderPlus,
  Lock,
  Music,
  RefreshCw,
  ShieldCheck,
  Square,
  Trash2,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  createApiClient,
  type LibraryRootRecord,
  unwrapApiData,
} from '../../api/client'

interface LibraryRootsPanelProps {
  onNotify: (msg: string) => void
  onClose?: () => void
  compact?: boolean
}

/**
 * 格式化扫描耗时文本（毫秒转可读秒/毫秒）。
 *
 * # 参数
 * - `ms`：耗时毫秒数
 *
 * # 返回值
 * - `string`：格式化耗时
 */
function formatScanDuration(ms: number | null | undefined): string {
  if (ms == null) return '—'
  if (ms < 1000) return `${ms}ms`
  return `${(ms / 1000).toFixed(1)}s`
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
  const [browsePath, setBrowsePath] = useState<string>('')
  const [showErrors, setShowErrors] = useState(false)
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

  const {
    data: browseData,
    isFetching: browseLoading,
    error: browseError,
  } = useQuery({
    queryKey: ['system-fs-browse', browsePath],
    enabled: browserOpen,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/system/fs/browse', {
        params: { query: browsePath ? { path: browsePath } : {} },
      })
      return unwrapApiData(resp)
    },
  })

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
  const percent =
    job && job.discovered_count > 0
      ? Math.min(
          100,
          Math.round((job.processed_count / job.discovered_count) * 100),
        )
      : isRunning
        ? 10
        : 100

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

      {/* Active / Recent Scan Progress Banner */}
      {job && (
        <div
          className="mb-3 rounded-lg border p-2.5 text-[11px]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 font-medium">
              <span>
                {job.status === 'running'
                  ? `正在${job.mode === 'incremental' ? '增量' : '全量'}扫描…`
                  : job.status === 'completed'
                    ? '最近一次扫描已完成'
                    : job.status === 'cancelled'
                      ? '最近一次扫描已取消'
                      : '扫描任务失败'}
              </span>
              <span
                className="font-mono-num"
                style={{ color: 'var(--text-secondary)' }}
              >
                {job.processed_count}/{job.discovered_count} · +
                {job.added_count} 新增 · ↻{job.updated_count} 更新 · ⏭
                {job.skipped_count} 跳过
                {job.pruned_count > 0 ? ` · 🧹${job.pruned_count} 清理` : ''}
                {job.error_count > 0 ? ` · ⚠${job.error_count} 失败` : ''}
              </span>
            </div>
            <span
              className="font-mono-num"
              style={{ color: 'var(--text-muted)' }}
            >
              {formatScanDuration(job.duration_ms)}
            </span>
          </div>

          {isRunning && (
            <div className="mt-2">
              <div
                className="h-1.5 w-full overflow-hidden rounded-full"
                style={{ background: 'var(--bg-hover)' }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{
                    width: `${percent}%`,
                    background: 'var(--accent-primary)',
                  }}
                />
              </div>
              {job.current_path && (
                <div
                  className="mt-1 truncate font-mono text-[10px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {job.current_path}
                </div>
              )}
            </div>
          )}

          {job.warnings.length > 0 && (
            <div className="mt-2 flex items-start gap-1.5 rounded border border-amber-500/35 bg-amber-500/10 px-2 py-1.5 text-[11px] text-amber-600 dark:text-amber-400">
              <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
              <div className="space-y-0.5">
                {job.warnings.map((w) => (
                  <div key={w}>{w}</div>
                ))}
              </div>
            </div>
          )}

          {job.errors.length > 0 && (
            <div className="mt-2">
              <button
                type="button"
                onClick={() => setShowErrors((prev) => !prev)}
                className="text-[11px] text-red-500 underline-offset-2 hover:underline"
              >
                {showErrors
                  ? '收起单曲失败明细'
                  : `查看 ${job.errors.length} 条单曲读取失败明细`}
              </button>
              {showErrors && (
                <div className="mt-1.5 max-h-32 space-y-1 overflow-y-auto rounded border border-red-400/30 bg-red-500/5 p-2 font-mono text-[10px]">
                  {job.errors.map((errItem) => (
                    <div key={`${errItem.path}-${errItem.error}`}>
                      <span className="text-red-500">{errItem.error}</span> —{' '}
                      <span style={{ color: 'var(--text-secondary)' }}>
                        {errItem.path}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </div>
      )}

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

      {/* Server Directory Browser */}
      {browserOpen && (
        <div
          className="mt-2.5 rounded-lg border p-2.5 text-xs"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
            <div className="flex min-w-0 items-center gap-1.5">
              {browseData?.parent_path != null && (
                <button
                  type="button"
                  onClick={() => setBrowsePath(browseData.parent_path ?? '')}
                  className="inline-flex h-6 items-center gap-1 rounded border px-2 text-[11px] hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <ArrowUp className="h-3 w-3" />
                  <span>上级</span>
                </button>
              )}
              <span
                className="truncate font-mono text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                {browseData?.current_path || '允许浏览的根目录'}
              </span>
            </div>
            {browseData?.current_path && (
              <button
                type="button"
                onClick={() => {
                  setNewPath(browseData.current_path)
                  setBrowserOpen(false)
                }}
                className="rounded px-2.5 py-1 text-[11px] font-medium"
                style={{
                  background: 'var(--text-primary)',
                  color: 'var(--bg-surface)',
                }}
              >
                选定当前目录
              </button>
            )}
          </div>

          {browseLoading ? (
            <div
              className="py-3 text-center"
              style={{ color: 'var(--text-muted)' }}
            >
              正在读取服务端目录…
            </div>
          ) : browseError ? (
            <div className="py-2 text-red-500">
              目录读取失败：
              {browseError instanceof Error
                ? browseError.message
                : String(browseError)}
            </div>
          ) : (browseData?.entries ?? []).length === 0 ? (
            <div className="py-2" style={{ color: 'var(--text-muted)' }}>
              当前目录下无可见子目录（可直接点击右上角「选定当前目录」）。
            </div>
          ) : (
            <div className="grid max-h-44 grid-cols-1 gap-1 overflow-y-auto sm:grid-cols-2">
              {(browseData?.entries ?? []).map((entry) => (
                <div
                  key={entry.path}
                  className="flex items-center justify-between gap-2 rounded border px-2 py-1.5 hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <button
                    type="button"
                    onClick={() => setBrowsePath(entry.path)}
                    className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
                  >
                    <Folder
                      className="h-3.5 w-3.5 shrink-0"
                      style={{ color: 'var(--accent-primary)' }}
                    />
                    <span className="truncate">{entry.name}</span>
                    {entry.has_audio_hint && (
                      <Music
                        className="h-3 w-3 shrink-0"
                        style={{ color: 'var(--signal-exclusive)' }}
                        aria-label="包含音频文件"
                      />
                    )}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setNewPath(entry.path)
                      setBrowserOpen(false)
                    }}
                    className="shrink-0 rounded border px-1.5 py-0.5 text-[10px]"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    选择
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  )
}
