import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ArrowUpRight,
  Fingerprint,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Square,
} from 'lucide-react'
import { useMemo } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import {
  computeCoveragePercent,
  DEFAULT_DUPLICATE_SIMILARITY_PCT,
} from './duplicatesUtils'

interface DuplicatesSummaryCardProps {
  onNotify: (msg: string) => void
  /** 点击「打开查重工作台」回调，用于唤起居中维护弹窗的查重标签页。 */
  onOpenWorkspace: () => void
}

/**
 * 设置页专用的「声学指纹与跨格式查重」紧凑摘要卡片：
 * - 不在设置页直接平铺几十组重复卡片，避免挤压下方设置项；
 * - 展示声学指纹覆盖率进度条、标签/本地统计与已检出重复组数；
 * - 提供「补算缺失指纹」与「打开查重工作台」一键直达操作。
 *
 * # 参数
 * - `onNotify`：通知回调
 * - `onOpenWorkspace`：打开专注查重工作台弹窗的回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DuplicatesSummaryCard({
  onNotify,
  onOpenWorkspace,
}: DuplicatesSummaryCardProps) {
  const queryClient = useQueryClient()

  const { data: statusData, isLoading: statusLoading } = useQuery({
    queryKey: ['library-fingerprint-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/fingerprints/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1500 : false),
  })

  const defaultMinSim = DEFAULT_DUPLICATE_SIMILARITY_PCT / 100
  const { data: duplicatesReport } = useQuery({
    queryKey: ['library-duplicates', defaultMinSim, false],
    staleTime: 60_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/duplicates', {
        params: {
          query: {
            min_similarity: defaultMinSim,
            include_dismissed: false,
          },
        },
      })
      return unwrapApiData(resp)
    },
  })

  const startComputeMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/fingerprints/compute', {
        body: { force: false },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ['library-fingerprint-status'],
      })
      onNotify(
        '已启动后台声学指纹补算（优先同步已有 ACOUSTID 标签，缺失再本地解码）',
      )
    },
    onError: (err) => {
      onNotify(
        `启动指纹计算失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const cancelComputeMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/fingerprints/cancel')
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({
        queryKey: ['library-fingerprint-status'],
      })
      onNotify(
        res.cancelled ? '已请求停止后台声学指纹计算' : '当前没有运行中的任务',
      )
    },
  })

  const coverage = statusData?.coverage
  const job = statusData?.job
  const isRunning = Boolean(statusData?.running)
  const coveragePct = computeCoveragePercent(coverage)
  const pendingCount =
    (coverage?.missing_songs ?? 0) + (coverage?.stale_songs ?? 0)
  const totalGroups = duplicatesReport?.total_groups ?? 0

  const jobPct = useMemo(() => {
    if (!job || job.total <= 0) return 0
    return Math.min(100, Math.round((job.processed / job.total) * 100))
  }, [job])

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <Fingerprint
              className="h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span className="font-semibold">声学指纹与跨格式查重</span>
            <span
              className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px]"
              style={{
                background: 'rgba(16, 185, 129, 0.12)',
                color: '#059669',
              }}
            >
              <ShieldCheck className="h-3 w-3" />
              只读安全 · 仅写 SQLite
            </span>
          </div>
          <p
            className="mt-1 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            优先极速同步音频内嵌 ACOUSTID
            标签，缺失曲目按需后台解码计算，支持跨格式查重、试听对比与安全归并。
          </p>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {isRunning ? (
            <button
              type="button"
              disabled={cancelComputeMutation.isPending}
              onClick={() => cancelComputeMutation.mutate()}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium"
              style={{
                borderColor: 'rgba(239, 68, 68, 0.45)',
                background: 'rgba(239, 68, 68, 0.08)',
                color: '#dc2626',
              }}
            >
              <Square className="h-3 w-3 fill-current" />
              <span>停止计算 ({jobPct}%)</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={
                startComputeMutation.isPending ||
                (coverage != null && pendingCount === 0)
              }
              onClick={() => startComputeMutation.mutate()}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <Sparkles className="h-3.5 w-3.5" />
              <span>
                {pendingCount > 0
                  ? `补算缺失指纹（${pendingCount}）`
                  : '指纹已就绪'}
              </span>
            </button>
          )}

          <button
            type="button"
            onClick={onOpenWorkspace}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <span>
              {totalGroups > 0
                ? `打开查重工作台（${totalGroups} 组）`
                : '打开查重工作台'}
            </span>
            <ArrowUpRight className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>

      {/* 覆盖率与重复统计摘要条 */}
      <div className="mt-3 space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <span style={{ color: 'var(--text-secondary)' }}>
              {statusLoading
                ? '正在读取覆盖率…'
                : `指纹覆盖：${coverage?.fingerprinted_songs ?? 0} / ${coverage?.total_songs ?? 0} 首（${coveragePct}%）`}
            </span>
            {isRunning && (
              <span
                className="inline-flex items-center gap-1 text-[11px]"
                style={{ color: 'var(--accent-primary)' }}
              >
                <RefreshCw className="h-3 w-3 animate-spin" />
                后台处理中 {job?.processed ?? 0}/{job?.total ?? 0}
              </span>
            )}
          </div>

          <div
            className="font-mono-num flex flex-wrap items-center gap-3 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            <span>标签提取 {coverage?.tag_source_songs ?? 0}</span>
            <span>本地计算 {coverage?.computed_source_songs ?? 0}</span>
            <span>
              已检出重复{' '}
              <strong style={{ color: 'var(--text-primary)' }}>
                {totalGroups}
              </strong>{' '}
              组（完全一致 {duplicatesReport?.exact_hash_groups ?? 0} · 跨格式{' '}
              {duplicatesReport?.acoustic_groups ?? 0}）
            </span>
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
    </div>
  )
}
