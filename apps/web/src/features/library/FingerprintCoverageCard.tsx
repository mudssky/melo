import {
  AlertTriangle,
  CheckCircle2,
  Fingerprint,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Square,
} from 'lucide-react'
import type {
  FingerprintCoverageSummary,
  FingerprintJobSnapshot,
} from './duplicatesUtils'

interface FingerprintCoverageCardProps {
  coverage?: FingerprintCoverageSummary | null
  job?: FingerprintJobSnapshot | null
  isRunning: boolean
  statusLoading: boolean
  coveragePct: number
  jobPct: number
  pendingCount: number
  startPending: boolean
  cancelPending: boolean
  onStartCompute: (force: boolean) => void
  onCancelCompute: () => void
}

/**
 * 声学指纹覆盖率与后台批算进度卡片：
 * - 展示标签提取 / 本地计算 / 待补算 / 已变更待刷新统计与覆盖率进度条；
 * - 提供后台低优先级补算、强制解码重算与运行中随时中止控制。
 */
export function FingerprintCoverageCard({
  coverage,
  job,
  isRunning,
  statusLoading,
  coveragePct,
  jobPct,
  pendingCount,
  startPending,
  cancelPending,
  onStartCompute,
  onCancelCompute,
}: FingerprintCoverageCardProps) {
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
            <Fingerprint
              className="h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <h3 className="text-sm font-semibold">声学指纹与跨格式查重</h3>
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
            基于纯 Rust Chromaprint 频谱特征识别跨格式同曲（如 FLAC 与 MP3
            320k）；补算时优先极速同步音频内嵌 ACOUSTID
            标签，缺失曲目再只读解码计算，绝不改写原文件。
          </p>
        </div>

        <div className="flex shrink-0 flex-wrap items-center gap-2">
          {isRunning ? (
            <button
              type="button"
              disabled={cancelPending}
              onClick={onCancelCompute}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium"
              style={{
                borderColor: 'rgba(239, 68, 68, 0.45)',
                background: 'rgba(239, 68, 68, 0.08)',
                color: '#dc2626',
              }}
            >
              <Square className="h-3 w-3 fill-current" />
              <span>停止计算</span>
            </button>
          ) : (
            <>
              <button
                type="button"
                disabled={
                  startPending || (coverage != null && pendingCount === 0)
                }
                onClick={() => onStartCompute(false)}
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>
                  {pendingCount > 0
                    ? `补算缺失指纹（${pendingCount}）`
                    : '指纹已全部就绪'}
                </span>
              </button>
              <button
                type="button"
                disabled={startPending || (coverage?.total_songs ?? 0) === 0}
                onClick={() => onStartCompute(true)}
                title="忽略音频内嵌 ACOUSTID 标签，对全库音频重新只读解码计算声学指纹"
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <RefreshCw className="h-3.5 w-3.5" />
                <span>强制解码重算</span>
              </button>
            </>
          )}
        </div>
      </div>

      {/* 覆盖率进度与分项统计 */}
      <div className="mt-3 space-y-2">
        <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <span style={{ color: 'var(--text-secondary)' }}>
            {statusLoading
              ? '正在读取指纹覆盖统计…'
              : `声学指纹覆盖率：${coverage?.fingerprinted_songs ?? 0} / ${coverage?.total_songs ?? 0} 首（${coveragePct}%）`}
          </span>
          <div
            className="font-mono-num flex flex-wrap items-center gap-3 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            <span>标签提取 {coverage?.tag_source_songs ?? 0}</span>
            <span>本地计算 {coverage?.computed_source_songs ?? 0}</span>
            <span>待补算 {coverage?.missing_songs ?? 0}</span>
            {(coverage?.stale_songs ?? 0) > 0 && (
              <span style={{ color: '#d97706' }}>
                已变更待刷新 {coverage?.stale_songs}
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

      {/* 后台计算实时进度条 */}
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
                  ? `后台计算中 ${job.processed}/${job.total}（${jobPct}%）${job.current_title ? ` · ${job.current_title}` : ''}`
                  : job.status === 'cancelled'
                    ? `上次计算已中止：已完成 ${job.computed} 首，跳过 ${job.skipped} 首`
                    : job.status === 'failed'
                      ? `计算异常：${job.last_error ?? '未知错误'}`
                      : `最近一次计算完成：新增 ${job.computed} 首 · 跳过 ${job.skipped} 首 · 失败 ${job.failed} 首`}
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
