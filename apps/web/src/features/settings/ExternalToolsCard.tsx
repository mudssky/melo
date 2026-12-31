import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  CheckCircle2,
  Download,
  Loader2,
  RefreshCw,
  Trash2,
  Wrench,
  XCircle,
} from 'lucide-react'
import { getErrorMessage } from '../../lib/format'
import {
  type ExternalToolStatus,
  fetchSystemTools,
  formatToolSourceLabel,
  removeManagedFfmpeg,
  removeManagedYtdlp,
  updateManagedFfmpeg,
  updateManagedYtdlp,
} from '../downloads/downloadApi'

interface ExternalToolsCardProps {
  onNotify: (msg: string) => void
}

function ToolRow({
  tool,
  description,
  actions,
}: {
  tool: ExternalToolStatus
  description: string
  actions?: React.ReactNode
}) {
  return (
    <div
      className="flex flex-wrap items-start justify-between gap-3 rounded-lg border px-3 py-2.5 text-xs"
      style={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          {tool.available ? (
            <CheckCircle2
              className="h-3.5 w-3.5 shrink-0"
              style={{ color: 'var(--signal-exclusive)' }}
            />
          ) : (
            <XCircle className="h-3.5 w-3.5 shrink-0 text-amber-500" />
          )}
          <span className="font-mono-num font-semibold">{tool.name}</span>
          <span
            className="rounded px-1.5 py-0.5 text-[10px] font-medium"
            style={{
              background: tool.available
                ? 'var(--signal-exclusive-soft)'
                : 'rgba(245, 158, 11, 0.14)',
              color: tool.available ? 'var(--signal-exclusive)' : '#d97706',
            }}
          >
            {formatToolSourceLabel(tool.source)}
          </span>
          {tool.version && (
            <span
              className="font-mono-num truncate text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              {tool.version}
            </span>
          )}
        </div>
        <div className="text-[11px]" style={{ color: 'var(--text-secondary)' }}>
          {description}
        </div>
        {tool.path ? (
          <div
            className="font-mono-num truncate text-[10.5px]"
            style={{ color: 'var(--text-muted)' }}
            title={tool.path}
          >
            生效路径：{tool.path}
          </div>
        ) : (
          tool.install_hint && (
            <div
              className="text-[10.5px]"
              style={{ color: 'var(--text-muted)' }}
            >
              {tool.install_hint}
            </div>
          )
        )}
      </div>
      {actions && (
        <div className="flex shrink-0 flex-wrap items-center gap-1.5">
          {actions}
        </div>
      )}
    </div>
  )
}

function ManagedToolActions({
  tool,
  isUpdating,
  isRemoving,
  onUpdate,
  onRemove,
  removeTitle,
}: {
  tool: ExternalToolStatus
  isUpdating: boolean
  isRemoving: boolean
  onUpdate: () => void
  onRemove: () => void
  removeTitle: string
}) {
  if (!tool.can_manage_update && !tool.managed_installed) {
    return null
  }
  return (
    <>
      {tool.can_manage_update && (
        <button
          type="button"
          disabled={isUpdating}
          onClick={onUpdate}
          className="melo-pressable inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-[11px] font-medium disabled:opacity-50"
          style={{
            background: 'var(--text-primary)',
            color: 'var(--bg-surface)',
          }}
        >
          {isUpdating ? (
            <Loader2 className="h-3 w-3 animate-spin" />
          ) : (
            <Download className="h-3 w-3" />
          )}
          <span>
            {isUpdating
              ? '拉取校验中…'
              : tool.managed_installed
                ? '更新托管版'
                : '安装/切到托管最新版'}
          </span>
        </button>
      )}
      {tool.managed_installed && (
        <button
          type="button"
          disabled={isRemoving}
          onClick={onRemove}
          title={removeTitle}
          className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] hover:border-red-400/50 hover:text-red-500 disabled:opacity-50"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <Trash2 className="h-3 w-3" />
          <span>切回系统版</span>
        </button>
      )}
    </>
  )
}

/**
 * 外部 CLI 工具链统一管理卡片（`ffmpeg` 与 `yt-dlp`）：
 * - 统一遵循「显式配置 / 环境变量 > Melo 托管目录 > 系统 PATH」查找优先级；
 * - `ffmpeg` 与 `yt-dlp` 均优先复用宿主机安装，同时支持在 WebUI 一键拉取托管静态二进制并校验 SHA256，以及一键移除托管版回退系统 PATH。
 */
export function ExternalToolsCard({ onNotify }: ExternalToolsCardProps) {
  const queryClient = useQueryClient()
  const {
    data: tools,
    isFetching,
    refetch,
  } = useQuery({
    queryKey: ['system-tools'],
    queryFn: fetchSystemTools,
    staleTime: 60_000,
  })

  const invalidateToolchainQueries = () => {
    void queryClient.invalidateQueries({ queryKey: ['system-tools'] })
    void queryClient.invalidateQueries({ queryKey: ['downloader-status'] })
    void queryClient.invalidateQueries({
      queryKey: ['system-stream-capabilities'],
    })
  }

  const updateFfmpegMutation = useMutation({
    mutationFn: () => updateManagedFfmpeg(),
    onSuccess: (res) => {
      invalidateToolchainQueries()
      onNotify(`✓ 已安装/更新托管版 ${res.version}（SHA256 校验通过）`)
    },
    onError: (err) => {
      onNotify(`安装/更新 ffmpeg 失败：${getErrorMessage(err)}`)
    },
  })

  const removeFfmpegMutation = useMutation({
    mutationFn: () => removeManagedFfmpeg(),
    onSuccess: () => {
      invalidateToolchainQueries()
      onNotify('✓ 已移除托管版 ffmpeg，恢复优先复用系统 PATH')
    },
    onError: (err) => {
      onNotify(`移除托管版 ffmpeg 失败：${getErrorMessage(err)}`)
    },
  })

  const updateYtdlpMutation = useMutation({
    mutationFn: () => updateManagedYtdlp(),
    onSuccess: (res) => {
      invalidateToolchainQueries()
      onNotify(`✓ 已更新托管版 yt-dlp ${res.version}（SHA256 校验通过）`)
    },
    onError: (err) => {
      onNotify(`更新 yt-dlp 失败：${getErrorMessage(err)}`)
    },
  })

  const removeYtdlpMutation = useMutation({
    mutationFn: () => removeManagedYtdlp(),
    onSuccess: () => {
      invalidateToolchainQueries()
      onNotify('✓ 已移除托管版 yt-dlp，恢复优先复用系统 PATH')
    },
    onError: (err) => {
      onNotify(`移除托管版 yt-dlp 失败：${getErrorMessage(err)}`)
    },
  })

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-2 flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 font-semibold">
          <Wrench
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>外部 CLI 工具链（ffmpeg / yt-dlp）</span>
        </div>
        <button
          type="button"
          disabled={isFetching}
          onClick={() => {
            void refetch().then(() => {
              void queryClient.invalidateQueries({
                queryKey: ['system-stream-capabilities'],
              })
              void queryClient.invalidateQueries({
                queryKey: ['downloader-status'],
              })
            })
          }}
          className="inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-50"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <RefreshCw
            className={`h-3 w-3 ${isFetching ? 'animate-spin' : ''}`}
          />
          <span>重新探测</span>
        </button>
      </div>

      <p className="mb-3 text-xs" style={{ color: 'var(--text-secondary)' }}>
        优先复用宿主机已安装的外部 CLI；查找顺序：显式配置/环境变量 &gt; Melo
        托管目录 &gt; 系统 PATH。
      </p>

      {tools ? (
        <div className="space-y-2">
          <ToolRow
            tool={tools.ffmpeg}
            description="用于浏览器按需流式转码、无损音轨封装（webm→opus）、MV 音视频合并与指定秒数封面截帧。"
            actions={
              <ManagedToolActions
                tool={tools.ffmpeg}
                isUpdating={updateFfmpegMutation.isPending}
                isRemoving={removeFfmpegMutation.isPending}
                onUpdate={() => updateFfmpegMutation.mutate()}
                onRemove={() => removeFfmpegMutation.mutate()}
                removeTitle="移除 Melo 托管版，切回使用宿主机系统 PATH 中的 ffmpeg"
              />
            }
          />
          <ToolRow
            tool={tools.ytdlp}
            description="用于「下载收歌」解析与拉取 YouTube / Bilibili 原轨、MV、字幕与弹幕（站点规则高频更新，支持独立热升级）。"
            actions={
              <ManagedToolActions
                tool={tools.ytdlp}
                isUpdating={updateYtdlpMutation.isPending}
                isRemoving={removeYtdlpMutation.isPending}
                onUpdate={() => updateYtdlpMutation.mutate()}
                onRemove={() => removeYtdlpMutation.mutate()}
                removeTitle="移除 Melo 托管版，切回使用宿主机系统 PATH 中的 yt-dlp"
              />
            }
          />
        </div>
      ) : (
        <div className="py-3 text-xs" style={{ color: 'var(--text-muted)' }}>
          正在探测外部工具链…
        </div>
      )}
    </div>
  )
}
