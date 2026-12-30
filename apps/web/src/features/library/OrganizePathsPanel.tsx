import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  FileText,
  FolderSync,
  Image as ImageIcon,
  Lock,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
} from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'

type OrganizeConflictPolicy = components['schemas']['OrganizeConflictPolicy']
type OrganizeItemStatus = components['schemas']['OrganizeItemStatus']
type OrganizePreviewItem = components['schemas']['OrganizePreviewItem']
type OrganizePreviewResponse = components['schemas']['OrganizePreviewResponse']
type OrganizeApplyResponse = components['schemas']['OrganizeApplyResponse']
type OrganizePresetsResponse = components['schemas']['OrganizePresetsResponse']
type LibraryRootRecord = components['schemas']['LibraryRootRecord']

interface OrganizePathsPanelProps {
  onNotify: (msg: string) => void
  /** 从只读提示一键跳转到「目录与后台扫描」页签解锁写回。 */
  onOpenRootsTab?: () => void
}

type DiffFilter =
  | 'changes'
  | 'all'
  | 'conflict_renamed'
  | 'skipped_read_only'
  | 'unchanged'
  | 'other_skipped'

const DEFAULT_TEMPLATE =
  '{{album_artist}}/{{album}}/{{track_number}} - {{title}}'
const PAGE_SIZE = 60

const STATUS_META: Record<
  OrganizeItemStatus,
  { label: string; bg: string; color: string }
> = {
  move: {
    label: '待移动',
    bg: 'var(--accent-soft)',
    color: 'var(--accent-primary)',
  },
  conflict_renamed: {
    label: '冲突消歧',
    bg: 'rgba(245, 158, 11, 0.14)',
    color: '#d97706',
  },
  unchanged: {
    label: '无需改动',
    bg: 'var(--bg-surface)',
    color: 'var(--text-muted)',
  },
  skipped_read_only: {
    label: '只读阻断',
    bg: 'rgba(239, 68, 68, 0.12)',
    color: '#dc2626',
  },
  skipped_conflict: {
    label: '冲突跳过',
    bg: 'rgba(245, 158, 11, 0.12)',
    color: '#b45309',
  },
  skipped_missing: {
    label: '文件缺失',
    bg: 'rgba(239, 68, 68, 0.1)',
    color: '#b91c1c',
  },
  skipped_no_root: {
    label: '无归属根',
    bg: 'var(--bg-surface)',
    color: 'var(--text-muted)',
  },
}

/**
 * 按模板整理曲库路径工作台：
 * - 强制先执行只读 Preview Diff，生成带 `plan_hash` 的变更计划；
 * - 展示每首曲目的相对路径变化与联动 Sidecar（歌词/单曲封面/可选目录封面复制）；
 * - 严格遵守服务端只读保护：存在只读阻断时禁用执行并引导一键跳转解锁；
 * - 可写状态下需二次确认才触发成组原子移动。
 *
 * # 参数
 * - `onNotify`：顶部通知回调
 * - `onOpenRootsTab`：跳转到「目录与后台扫描」标签页的回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function OrganizePathsPanel({
  onNotify,
  onOpenRootsTab,
}: OrganizePathsPanelProps) {
  const queryClient = useQueryClient()
  const templateInputRef = useRef<HTMLInputElement | null>(null)

  const [template, setTemplate] = useState(DEFAULT_TEMPLATE)
  const [rootId, setRootId] = useState<string>('')
  const [targetRootId, setTargetRootId] = useState<string>('')
  const [conflictPolicy, setConflictPolicy] =
    useState<OrganizeConflictPolicy>('suffix')
  const [copyDirCover, setCopyDirCover] = useState(false)
  const [pruneEmptyDirs, setPruneEmptyDirs] = useState(false)

  const [preview, setPreview] = useState<OrganizePreviewResponse | null>(null)
  const [lastApply, setLastApply] = useState<OrganizeApplyResponse | null>(null)
  const [confirmingApply, setConfirmingApply] = useState(false)
  const [diffFilter, setDiffFilter] = useState<DiffFilter>('changes')
  const [searchText, setSearchText] = useState('')
  const [page, setPage] = useState(1)
  const [showVariables, setShowVariables] = useState(true)

  const { data: presetsData } = useQuery<OrganizePresetsResponse>({
    queryKey: ['library', 'organize', 'presets'],
    queryFn: async () => {
      const api = createApiClient()
      const res = await api.GET('/api/library/organize/presets')
      return unwrapApiData(res)
    },
    staleTime: 5 * 60 * 1000,
  })

  const { data: roots = [] } = useQuery<LibraryRootRecord[]>({
    queryKey: ['library-roots'],
    queryFn: async () => {
      const api = createApiClient()
      const res = await api.GET('/api/library/roots')
      const data = unwrapApiData(res)
      return data.items ?? []
    },
    staleTime: 30_000,
  })

  const invalidatePreview = () => {
    setConfirmingApply(false)
    setLastApply(null)
  }

  const previewMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const res = await api.POST('/api/library/organize/preview', {
        body: {
          template: template.trim(),
          root_id: rootId ? Number(rootId) : null,
          target_root_id: targetRootId ? Number(targetRootId) : null,
          conflict_policy: conflictPolicy,
          copy_dir_cover: copyDirCover,
          prune_empty_dirs: pruneEmptyDirs,
        },
      })
      return unwrapApiData(res)
    },
    onSuccess: (data) => {
      setPreview(data)
      setLastApply(null)
      setConfirmingApply(false)
      setPage(1)
      if (data.blocked_by_read_only) {
        setDiffFilter('skipped_read_only')
      } else if (data.will_move_count > 0) {
        setDiffFilter('changes')
      } else {
        setDiffFilter('all')
      }
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '预览路径整理计划失败')
    },
  })

  const applyMutation = useMutation({
    mutationFn: async (planHash: string) => {
      const api = createApiClient()
      const res = await api.POST('/api/library/organize/apply', {
        body: {
          template: template.trim(),
          root_id: rootId ? Number(rootId) : null,
          target_root_id: targetRootId ? Number(targetRootId) : null,
          conflict_policy: conflictPolicy,
          copy_dir_cover: copyDirCover,
          prune_empty_dirs: pruneEmptyDirs,
          expected_plan_hash: planHash,
        },
      })
      return unwrapApiData(res)
    },
    onSuccess: (result) => {
      setLastApply(result)
      setConfirmingApply(false)
      setPreview(null)
      void queryClient.invalidateQueries({ queryKey: ['library'] })
      void queryClient.invalidateQueries({ queryKey: ['library-roots'] })
      void queryClient.invalidateQueries({ queryKey: ['folders'] })
      void queryClient.invalidateQueries({ queryKey: ['albums'] })
      void queryClient.invalidateQueries({ queryKey: ['artists'] })
      const summary = `已整理 ${result.moved_songs} 首曲目、联动 ${result.moved_sidecars} 个 Sidecar${
        result.pruned_empty_dirs > 0
          ? `，清理 ${result.pruned_empty_dirs} 个空目录`
          : ''
      }${result.failed_songs > 0 ? `（${result.failed_songs} 首失败已自动回滚）` : ''}`
      onNotify(summary)
    },
    onError: (err) => {
      setConfirmingApply(false)
      onNotify(err instanceof Error ? err.message : '执行路径整理失败')
    },
  })

  const insertVariableToken = (token: string) => {
    const input = templateInputRef.current
    invalidatePreview()
    if (!input) {
      setTemplate((prev) => `${prev}${token}`)
      return
    }
    const start = input.selectionStart ?? template.length
    const end = input.selectionEnd ?? template.length
    const next = `${template.slice(0, start)}${token}${template.slice(end)}`
    setTemplate(next)
    requestAnimationFrame(() => {
      input.focus()
      const cursor = start + token.length
      input.setSelectionRange(cursor, cursor)
    })
  }

  const filteredItems = useMemo<OrganizePreviewItem[]>(() => {
    if (!preview) return []
    const needle = searchText.trim().toLowerCase()
    return preview.items.filter((item) => {
      const statusOk =
        diffFilter === 'all'
          ? true
          : diffFilter === 'changes'
            ? item.status === 'move' || item.status === 'conflict_renamed'
            : diffFilter === 'conflict_renamed'
              ? item.status === 'conflict_renamed'
              : diffFilter === 'skipped_read_only'
                ? item.status === 'skipped_read_only'
                : diffFilter === 'unchanged'
                  ? item.status === 'unchanged'
                  : item.status === 'skipped_conflict' ||
                    item.status === 'skipped_missing' ||
                    item.status === 'skipped_no_root'
      if (!statusOk) return false
      if (!needle) return true
      return (
        item.title.toLowerCase().includes(needle) ||
        (item.artist ?? '').toLowerCase().includes(needle) ||
        item.source_relative.toLowerCase().includes(needle) ||
        item.target_relative.toLowerCase().includes(needle)
      )
    })
  }, [preview, diffFilter, searchText])

  const totalPages = Math.max(1, Math.ceil(filteredItems.length / PAGE_SIZE))
  const safePage = Math.min(page, totalPages)
  const visibleItems = filteredItems.slice(
    (safePage - 1) * PAGE_SIZE,
    safePage * PAGE_SIZE,
  )

  const canApply =
    preview != null &&
    !preview.blocked_by_read_only &&
    preview.will_move_count > 0 &&
    !previewMutation.isPending &&
    !applyMutation.isPending

  return (
    <div className="space-y-4">
      {/* 顶部说明 */}
      <div
        className="rounded-xl border p-3.5 text-xs leading-relaxed"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-secondary)',
        }}
      >
        <div
          className="mb-1 flex items-center gap-1.5 font-medium"
          style={{ color: 'var(--text-primary)' }}
        >
          <FolderSync
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>
            按模板整理曲库路径（预览 Diff + 音频 / Sidecar 成组原子移动）
          </span>
        </div>
        <p>
          日常修改标签不会变动磁盘文件；需要批量规范目录时，请先点击「预览变更
          Diff」核对路径与同名歌词/封面联动清单，再确认执行。移动过程自动同步
          SQLite，歌单引用、收藏/评分、播放统计与 <code>audio_hash</code>{' '}
          均不断链。
        </p>
      </div>

      {/* 模板与参数配置卡 */}
      <div
        className="space-y-3 rounded-xl border p-4"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {/* 内置预设 */}
        {presetsData && presetsData.presets.length > 0 && (
          <div className="space-y-1.5">
            <div
              className="text-xs font-medium"
              style={{ color: 'var(--text-secondary)' }}
            >
              常用预设模板
            </div>
            <div className="flex flex-wrap gap-1.5">
              {presetsData.presets.map((preset) => {
                const active = template.trim() === preset.template
                return (
                  <button
                    key={preset.id}
                    type="button"
                    title={preset.description}
                    onClick={() => {
                      setTemplate(preset.template)
                      setPreview(null)
                      invalidatePreview()
                    }}
                    className="rounded-full border px-2.5 py-1 text-xs transition"
                    style={{
                      background: active
                        ? 'var(--accent-soft)'
                        : 'var(--bg-canvas)',
                      borderColor: active
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                      fontWeight: active ? 500 : 400,
                    }}
                  >
                    {preset.label}
                  </button>
                )
              })}
            </div>
          </div>
        )}

        {/* 自定义模板输入 */}
        <div className="space-y-1.5">
          <div className="flex items-center justify-between gap-2">
            <label
              htmlFor="organize-template-input"
              className="text-xs font-medium"
              style={{ color: 'var(--text-primary)' }}
            >
              路径模板（不含文件扩展名，自动保留原音频后缀）
            </label>
            <button
              type="button"
              onClick={() => setShowVariables((v) => !v)}
              className="inline-flex items-center gap-1 text-xs transition hover:underline"
              style={{ color: 'var(--text-secondary)' }}
            >
              <span>{showVariables ? '收起变量' : '展开变量'}</span>
              {showVariables ? (
                <ChevronUp className="h-3.5 w-3.5" />
              ) : (
                <ChevronDown className="h-3.5 w-3.5" />
              )}
            </button>
          </div>

          <input
            ref={templateInputRef}
            id="organize-template-input"
            type="text"
            value={template}
            onChange={(e) => {
              setTemplate(e.target.value)
              setPreview(null)
              invalidatePreview()
            }}
            placeholder="{{album_artist}}/{{album}}/{{track_number}} - {{title}}"
            className="h-9 w-full rounded-lg border px-3 font-mono text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />

          {/* 可点击插入的变量胶囊 */}
          {showVariables && presetsData && presetsData.variables.length > 0 && (
            <div className="flex flex-wrap gap-1.5 pt-1">
              {presetsData.variables.map((v) => (
                <button
                  key={v.name}
                  type="button"
                  title={`${v.description}（示例：${v.example}）`}
                  onClick={() => insertVariableToken(v.token)}
                  className="rounded border px-2 py-0.5 font-mono text-[11px] transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  {v.token}
                </button>
              ))}
            </div>
          )}
        </div>

        {/* 范围、目标根与冲突策略 */}
        <div className="grid grid-cols-1 gap-3 pt-1 sm:grid-cols-3">
          <label className="space-y-1 text-xs">
            <span style={{ color: 'var(--text-secondary)' }}>源曲库范围</span>
            <select
              aria-label="源曲库范围"
              value={rootId}
              onChange={(e) => {
                setRootId(e.target.value)
                setPreview(null)
                invalidatePreview()
              }}
              className="h-8 w-full rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="">全部已注册曲库目录</option>
              {roots.map((r) => (
                <option key={r.id} value={String(r.id)}>
                  {r.name || r.path} {r.read_only ? '(只读)' : ''}
                </option>
              ))}
            </select>
          </label>

          <label className="space-y-1 text-xs">
            <span style={{ color: 'var(--text-secondary)' }}>目标根目录</span>
            <select
              aria-label="目标根目录"
              value={targetRootId}
              onChange={(e) => {
                setTargetRootId(e.target.value)
                setPreview(null)
                invalidatePreview()
              }}
              className="h-8 w-full rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="">原地保持在各自曲库根内</option>
              {roots.map((r) => (
                <option key={r.id} value={String(r.id)}>
                  {r.name || r.path} {r.read_only ? '(只读)' : ''}
                </option>
              ))}
            </select>
          </label>

          <label className="space-y-1 text-xs">
            <span style={{ color: 'var(--text-secondary)' }}>重名冲突策略</span>
            <select
              aria-label="重名冲突策略"
              value={conflictPolicy}
              onChange={(e) => {
                setConflictPolicy(e.target.value as OrganizeConflictPolicy)
                setPreview(null)
                invalidatePreview()
              }}
              className="h-8 w-full rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-canvas)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="suffix">自动追加编号 (2)、(3)</option>
              <option value="skip">遇到重名直接跳过</option>
            </select>
          </label>
        </div>

        {/* 安全选项与预览按钮 */}
        <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
          <div className="flex flex-wrap items-center gap-4 text-xs">
            <label
              className="inline-flex cursor-pointer items-center gap-1.5"
              style={{ color: 'var(--text-secondary)' }}
            >
              <input
                type="checkbox"
                checked={copyDirCover}
                onChange={(e) => {
                  setCopyDirCover(e.target.checked)
                  setPreview(null)
                  invalidatePreview()
                }}
              />
              <span>按需复制目录共享封面（原文件不动）</span>
            </label>

            <label
              className="inline-flex cursor-pointer items-center gap-1.5"
              style={{ color: 'var(--text-secondary)' }}
            >
              <input
                type="checkbox"
                checked={pruneEmptyDirs}
                onChange={(e) => {
                  setPruneEmptyDirs(e.target.checked)
                  setPreview(null)
                  invalidatePreview()
                }}
              />
              <span>移动后清理源目录内空文件夹</span>
            </label>
          </div>

          <button
            type="button"
            disabled={!template.trim() || previewMutation.isPending}
            onClick={() => previewMutation.mutate()}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg px-3.5 text-xs font-medium text-white transition disabled:opacity-50"
            style={{ background: 'var(--accent-primary)' }}
          >
            {previewMutation.isPending ? (
              <RefreshCw className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Sparkles className="h-3.5 w-3.5" />
            )}
            <span>
              {previewMutation.isPending ? '正在生成预览…' : '预览变更 Diff'}
            </span>
          </button>
        </div>
      </div>

      {/* 最近一次执行结果反馈 */}
      {lastApply && (
        <div
          className="rounded-xl border p-3.5 text-xs"
          style={{
            background:
              lastApply.failed_songs > 0
                ? 'rgba(245, 158, 11, 0.08)'
                : 'rgba(16, 185, 129, 0.08)',
            borderColor:
              lastApply.failed_songs > 0
                ? 'rgba(245, 158, 11, 0.35)'
                : 'rgba(16, 185, 129, 0.35)',
            color: 'var(--text-primary)',
          }}
        >
          <div className="flex items-center gap-1.5 font-medium">
            <CheckCircle2 className="h-4 w-4 text-emerald-600" />
            <span>
              整理执行完成：成功移动 {lastApply.moved_songs} 首曲目、联动{' '}
              {lastApply.moved_sidecars} 个 Sidecar
              {lastApply.pruned_empty_dirs > 0
                ? `、清理 ${lastApply.pruned_empty_dirs} 个空目录`
                : ''}
              {lastApply.failed_songs > 0
                ? `（${lastApply.failed_songs} 首失败已自动回滚）`
                : ''}
            </span>
          </div>
          {lastApply.errors.length > 0 && (
            <ul className="mt-2 space-y-1 font-mono text-[11px] text-amber-700">
              {lastApply.errors.slice(0, 10).map((e) => (
                <li key={`${e.song_id}-${e.source_path}`}>
                  #{e.song_id} {e.source_path}: {e.error}
                </li>
              ))}
            </ul>
          )}
        </div>
      )}

      {/* 预览结果区 */}
      {preview && (
        <div className="space-y-3">
          {/* 统计摘要卡片 */}
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-5">
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                待移动曲目
              </div>
              <div
                className="mt-0.5 text-base font-semibold"
                style={{ color: 'var(--accent-primary)' }}
              >
                {preview.will_move_count}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                联动 Sidecar
              </div>
              <div
                className="mt-0.5 text-base font-semibold"
                style={{ color: 'var(--text-primary)' }}
              >
                {preview.sidecar_operations_count}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                冲突自动消歧
              </div>
              <div
                className="mt-0.5 text-base font-semibold"
                style={{
                  color:
                    preview.conflict_renamed_count > 0
                      ? '#d97706'
                      : 'var(--text-primary)',
                }}
              >
                {preview.conflict_renamed_count}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                无需改动
              </div>
              <div
                className="mt-0.5 text-base font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                {preview.unchanged_count}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                只读 / 跳过
              </div>
              <div
                className="mt-0.5 text-base font-semibold"
                style={{
                  color:
                    preview.read_only_blocked_count > 0
                      ? '#dc2626'
                      : 'var(--text-secondary)',
                }}
              >
                {preview.read_only_blocked_count +
                  preview.skipped_conflict_count +
                  preview.skipped_missing_count +
                  preview.skipped_no_root_count}
              </div>
            </div>
          </div>

          {/* 只读阻断横幅 */}
          {preview.blocked_by_read_only && (
            <div
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border p-3 text-xs"
              style={{
                background: 'rgba(239, 68, 68, 0.08)',
                borderColor: 'rgba(239, 68, 68, 0.3)',
                color: '#b91c1c',
              }}
            >
              <div className="flex items-center gap-2">
                <Lock className="h-4 w-4 shrink-0" />
                <span>
                  有 {preview.read_only_blocked_count}{' '}
                  首曲目所在源目录或目标目录处于只读保护状态，当前仅允许预览
                  Diff，禁止移动原文件。
                </span>
              </div>
              {onOpenRootsTab && (
                <button
                  type="button"
                  onClick={onOpenRootsTab}
                  className="rounded-md border px-2.5 py-1 text-xs font-medium transition hover:bg-white/60"
                  style={{ borderColor: 'rgba(239, 68, 68, 0.45)' }}
                >
                  去目录管理解锁写回
                </button>
              )}
            </div>
          )}

          {/* 执行控制栏（带二次确认防误触） */}
          {!preview.blocked_by_read_only && preview.will_move_count > 0 && (
            <div
              className="flex flex-wrap items-center justify-between gap-3 rounded-xl border p-3 text-xs"
              style={{
                background: confirmingApply
                  ? 'rgba(245, 158, 11, 0.1)'
                  : 'var(--bg-surface)',
                borderColor: confirmingApply
                  ? 'rgba(245, 158, 11, 0.45)'
                  : 'var(--border-subtle)',
              }}
            >
              <div
                className="flex items-center gap-2"
                style={{ color: 'var(--text-primary)' }}
              >
                {confirmingApply ? (
                  <AlertTriangle className="h-4 w-4 shrink-0 text-amber-600" />
                ) : (
                  <ShieldCheck
                    className="h-4 w-4 shrink-0"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                )}
                <span>
                  {confirmingApply
                    ? `请再次确认：将原子移动 ${preview.will_move_count} 首音频与 ${preview.sidecar_operations_count} 个 Sidecar（单首失败自动回滚）。`
                    : `计划已校验就绪（摘要 ${preview.plan_hash.slice(0, 8)}），确认无误后可执行移动。`}
                </span>
              </div>

              <div className="flex items-center gap-2">
                {confirmingApply ? (
                  <>
                    <button
                      type="button"
                      disabled={applyMutation.isPending}
                      onClick={() => setConfirmingApply(false)}
                      className="h-8 rounded-md border px-3 text-xs transition"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      disabled={!canApply}
                      onClick={() => applyMutation.mutate(preview.plan_hash)}
                      className="inline-flex h-8 items-center gap-1.5 rounded-md bg-amber-600 px-3.5 text-xs font-medium text-white transition hover:bg-amber-700 disabled:opacity-50"
                    >
                      {applyMutation.isPending && (
                        <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                      )}
                      <span>
                        {applyMutation.isPending
                          ? '正在移动中…'
                          : '确认立即执行整理'}
                      </span>
                    </button>
                  </>
                ) : (
                  <button
                    type="button"
                    disabled={!canApply}
                    onClick={() => setConfirmingApply(true)}
                    className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium text-white transition disabled:opacity-50"
                    style={{ background: 'var(--accent-primary)' }}
                  >
                    <FolderSync className="h-3.5 w-3.5" />
                    <span>执行整理（{preview.will_move_count} 首）</span>
                  </button>
                )}
              </div>
            </div>
          )}

          {/* 过滤条与搜索 */}
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  ['changes', `待移动 (${preview.will_move_count})`],
                  ['all', `全部 (${preview.items.length})`],
                  [
                    'conflict_renamed',
                    `冲突消歧 (${preview.conflict_renamed_count})`,
                  ],
                  [
                    'skipped_read_only',
                    `只读阻断 (${preview.read_only_blocked_count})`,
                  ],
                  ['unchanged', `无需改动 (${preview.unchanged_count})`],
                ] as const
              ).map(([key, label]) => {
                const active = diffFilter === key
                return (
                  <button
                    key={key}
                    type="button"
                    onClick={() => {
                      setDiffFilter(key)
                      setPage(1)
                    }}
                    className="rounded-full border px-2.5 py-1 text-xs transition"
                    style={{
                      background: active
                        ? 'var(--accent-soft)'
                        : 'var(--bg-surface)',
                      borderColor: active
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    {label}
                  </button>
                )
              })}
            </div>

            <div className="relative flex items-center">
              <Search
                className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
                style={{ color: 'var(--text-muted)' }}
              />
              <input
                type="search"
                value={searchText}
                onChange={(e) => {
                  setSearchText(e.target.value)
                  setPage(1)
                }}
                placeholder="筛选曲名或路径…"
                className="h-7 w-48 rounded-md border pr-2.5 pl-7 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
          </div>

          {/* Diff 列表 */}
          <div
            className="divide-y rounded-xl border"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {visibleItems.length === 0 ? (
              <div
                className="p-6 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                当前筛选条件下暂无路径变更条目。
              </div>
            ) : (
              visibleItems.map((item) => {
                const badge = STATUS_META[item.status]
                return (
                  <div
                    key={item.song_id}
                    className="space-y-1.5 p-3 text-xs"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex min-w-0 items-center gap-2">
                        <span
                          className="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
                          style={{ background: badge.bg, color: badge.color }}
                        >
                          {badge.label}
                        </span>
                        <span
                          className="truncate font-medium"
                          style={{ color: 'var(--text-primary)' }}
                        >
                          {item.title}
                        </span>
                        {item.artist && (
                          <span
                            className="truncate"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            · {item.artist}
                          </span>
                        )}
                      </div>
                      {item.sidecars.length > 0 && (
                        <span
                          className="shrink-0 text-[11px]"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          联动 {item.sidecars.length} 个 Sidecar
                        </span>
                      )}
                    </div>

                    <div className="flex flex-col gap-1 font-mono text-[11px] sm:flex-row sm:items-center sm:gap-2">
                      <span
                        className="break-all"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {item.source_relative}
                      </span>
                      <ArrowRight
                        className="hidden h-3 w-3 shrink-0 sm:inline"
                        style={{ color: 'var(--text-muted)' }}
                      />
                      <span
                        className="break-all font-medium"
                        style={{ color: 'var(--text-primary)' }}
                      >
                        {item.target_relative}
                      </span>
                    </div>

                    {item.reason && (
                      <div
                        className="text-[11px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {item.reason}
                      </div>
                    )}

                    {item.sidecars.length > 0 && (
                      <div className="flex flex-wrap gap-1.5 pt-0.5">
                        {item.sidecars.map((sc) => (
                          <span
                            key={`${sc.action}-${sc.source_path}`}
                            className="inline-flex items-center gap-1 rounded border px-1.5 py-0.5 font-mono text-[10px]"
                            style={{
                              background: 'var(--bg-canvas)',
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            {sc.action === 'move_lyrics' ? (
                              <FileText className="h-3 w-3" />
                            ) : (
                              <ImageIcon className="h-3 w-3" />
                            )}
                            <span>
                              {sc.action === 'copy_dir_cover'
                                ? '复制目录封面'
                                : sc.action === 'move_lyrics'
                                  ? '歌词'
                                  : '单曲封面'}
                              :{' '}
                              {sc.target_path.split('/').pop() ??
                                sc.target_path}
                            </span>
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                )
              })
            )}
          </div>

          {/* 轻量分页 */}
          {totalPages > 1 && (
            <div className="flex items-center justify-between text-xs">
              <span style={{ color: 'var(--text-muted)' }}>
                第 {safePage} / {totalPages} 页（共 {filteredItems.length} 条
                {preview.truncated ? '，后端预览已按上限截断' : ''}）
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={safePage <= 1}
                  onClick={() => setPage((p) => Math.max(1, p - 1))}
                  className="rounded border px-2.5 py-1 disabled:opacity-40"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  上一页
                </button>
                <button
                  type="button"
                  disabled={safePage >= totalPages}
                  onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                  className="rounded border px-2.5 py-1 disabled:opacity-40"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  下一页
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
