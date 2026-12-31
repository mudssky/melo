import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  AudioWaveform,
  CheckCircle2,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Square,
} from 'lucide-react'
import { useMemo } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import {
  computeLandmarkCoveragePercent,
  formatRecognizeIndexBytes,
} from './recognizeUtils'

interface LandmarkIndexCardProps {
  onNotify: (msg: string) => void
}

/**
 * 离线听歌识曲 Landmark 星座图索引覆盖率与后台构建控制卡片（嵌入曲库维护面板）。
 *
 * # 参数
 * - `onNotify`：Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LandmarkIndexCard({ onNotify }: LandmarkIndexCardProps) {
  const queryClient = useQueryClient()

  const { data: statusData, isLoading } = useQuery({
    queryKey: ['library-recognize-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/recognize/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1500 : false),
  })

  const startMutation = useMutation({
    mutationFn: async (force: boolean) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/recognize/index', {
        body: { force },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ['library-recognize-status'],
      })
      onNotify('已启动后台 Landmark 星座图索引构建（仅存本地 SQLite）')
    },
    onError: (err) => {
      onNotify(
        `启动识曲索引构建失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const cancelMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/recognize/index/cancel')
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ['library-recognize-status'],
      })
      onNotify('已发送停止识曲索引构建请求')
    },
  })

  const coverage = statusData?.coverage
  const job = statusData?.job
  const isRunning = Boolean(statusData?.running)
  const coveragePct = computeLandmarkCoveragePercent(coverage)
  const pendingCount =
    (coverage?.missing_songs ?? 0) + (coverage?.stale_songs ?? 0)
  const jobPct = useMemo(() => {
    if (!job || job.total <= 0) return 0
    return Math.min(100, Math.round((job.processed / job.total) * 100))
  }, [job])

  return (
    <div
      className="rounded-xl border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex items-center gap-2">
            <AudioWaveform
              className="h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <h3 className="text-sm font-semibold">
              离线听歌识曲索引（Landmark 星座图）
            </h3>
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px]"
              style={{
                background: 'rgba(16, 185, 129, 0.12)',
                color: '#059669',
              }}
            >
              <ShieldCheck className="h-3 w-3" />
              仅存本地 SQLite · 不写回原音频
            </span>
          </div>
          <p
            className="mt-1 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            基于纯 Rust STFT 时频星座图配对，支持曲库内任意位置 5~15
            秒片段、浏览器麦克风及本机系统声音实时离线识曲，精确返回曲中时间偏移。
          </p>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {isRunning ? (
            <button
              type="button"
              disabled={cancelMutation.isPending}
              onClick={() => cancelMutation.mutate()}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium"
              style={{
                borderColor: 'rgba(239, 68, 68, 0.45)',
                background: 'rgba(239, 68, 68, 0.08)',
                color: '#dc2626',
              }}
            >
              <Square className="h-3 w-3 fill-current" />
              <span>停止构建</span>
            </button>
          ) : (
            <>
              <button
                type="button"
                disabled={
                  startMutation.isPending ||
                  (coverage != null && pendingCount === 0)
                }
                onClick={() => startMutation.mutate(false)}
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>
                  {pendingCount > 0
                    ? `补算识曲索引（${pendingCount}）`
                    : '识曲索引已就绪'}
                </span>
              </button>
              <button
                type="button"
                disabled={
                  startMutation.isPending || (coverage?.total_songs ?? 0) === 0
                }
                onClick={() => startMutation.mutate(true)}
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <RefreshCw className="h-3.5 w-3.5" />
                <span>全量重建</span>
              </button>
            </>
          )}
        </div>
      </div>

      <div className="mt-3 space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <span style={{ color: 'var(--text-secondary)' }}>
            {isLoading
              ? '正在读取星座图索引统计…'
              : `识曲索引覆盖率：${coverage?.indexed_songs ?? 0} / ${coverage?.total_songs ?? 0} 首（${coveragePct}%）`}
          </span>
          <div
            className="font-mono-num flex flex-wrap items-center gap-3 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            <span>
              特征点 {(coverage?.total_landmarks ?? 0).toLocaleString()}
            </span>
            <span>
              本地占用 {formatRecognizeIndexBytes(coverage?.index_bytes ?? 0)}
            </span>
            <span>待补算 {coverage?.missing_songs ?? 0}</span>
            {(coverage?.stale_songs ?? 0) > 0 && (
              <span style={{ color: '#d97706' }}>
                已变更 {coverage?.stale_songs}
              </span>
            )}
          </div>
        </div>

        <div
          className="h-1.5 w-full overflow-hidden rounded-full"
          style={{ background: 'var(--bg-elevated)' }}
        >
          <div
            className="h-full rounded-full transition-all duration-300"
            style={{
              width: `${coveragePct}%`,
              background: 'var(--accent-primary)',
            }}
          />
        </div>
      </div>

      {job && (isRunning || job.status !== 'idle') && (
        <div
          className="mt-3 rounded-lg border px-3 py-2 text-xs"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex min-w-0 items-center gap-2">
              {isRunning ? (
                <RefreshCw
                  className="h-3.5 w-3.5 shrink-0 animate-spin"
                  style={{ color: 'var(--accent-primary)' }}
                />
              ) : job.failed > 0 && job.status !== 'failed' ? (
                <AlertTriangle
                  className="h-3.5 w-3.5 shrink-0"
                  style={{ color: '#d97706' }}
                />
              ) : (
                <CheckCircle2
                  className="h-3.5 w-3.5 shrink-0"
                  style={{
                    color:
                      job.status === 'failed'
                        ? '#dc2626'
                        : 'var(--accent-primary)',
                  }}
                />
              )}
              <span className="truncate font-medium">
                {isRunning
                  ? `索引构建中 ${job.processed}/${job.total}（${jobPct}%）${job.current_title ? ` · ${job.current_title}` : ''}`
                  : job.status === 'cancelled'
                    ? `构建已中止：完成 ${job.indexed} 首，跳过 ${job.skipped} 首`
                    : job.status === 'failed'
                      ? `构建异常：${job.last_error ?? '未知错误'}`
                      : `最近构建完成：新增 ${job.indexed} 首 · 跳过 ${job.skipped} 首 · 失败 ${job.failed} 首`}
              </span>
            </div>
            <span
              className="font-mono-num shrink-0 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              {(job.elapsed_ms / 1000).toFixed(1)}s
            </span>
          </div>
          {job.failed > 0 && job.last_error && job.status !== 'failed' && (
            <div
              className="mt-1.5 flex items-start gap-1.5 break-all text-[11px]"
              style={{ color: '#dc2626' }}
              title={job.last_error}
            >
              <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" />
              <span className="line-clamp-2">
                最近失败原因：{job.last_error}
              </span>
            </div>
          )}
          {isRunning && job.total > 0 && (
            <div
              className="mt-2 h-1 w-full overflow-hidden rounded-full"
              style={{ background: 'var(--bg-elevated)' }}
            >
              <div
                className="h-full rounded-full transition-all duration-300"
                style={{
                  width: `${jobPct}%`,
                  background: 'var(--accent-primary)',
                }}
              />
            </div>
          )}
        </div>
      )}
    </div>
  )
}
