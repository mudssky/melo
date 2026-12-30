import { AlertTriangle } from 'lucide-react'
import { useState } from 'react'
import type { ScanProgressSnapshot } from '../../api/client'

interface ScanProgressBannerProps {
  job: ScanProgressSnapshot
  isRunning: boolean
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
export function formatScanDuration(ms: number | null | undefined): string {
  if (ms == null) return '—'
  if (ms < 1000) return `${ms}ms`
  return `${(ms / 1000).toFixed(1)}s`
}

/**
 * 后台曲库扫描进度横幅：展示当前/最近一次任务的状态统计、进度条、掉盘告警与单曲失败明细。
 *
 * # 参数
 * - `job`：扫描任务快照
 * - `isRunning`：任务是否仍在运行
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ScanProgressBanner({
  job,
  isRunning,
}: ScanProgressBannerProps) {
  const [showErrors, setShowErrors] = useState(false)
  const percent =
    job.discovered_count > 0
      ? Math.min(
          100,
          Math.round((job.processed_count / job.discovered_count) * 100),
        )
      : isRunning
        ? 10
        : 100

  return (
    <div
      className="melo-view-enter mb-3 rounded-lg border p-2.5 text-[11px]"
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
            {job.processed_count}/{job.discovered_count} · +{job.added_count}{' '}
            新增 · ↻{job.updated_count} 更新 · ⏭{job.skipped_count} 跳过
            {(job.moved_count ?? 0) > 0
              ? ` · ↪${job.moved_count} 移动认亲`
              : ''}
            {job.pruned_count > 0 ? ` · 🧹${job.pruned_count} 清理` : ''}
            {job.error_count > 0 ? ` · ⚠${job.error_count} 失败` : ''}
          </span>
        </div>
        <span className="font-mono-num" style={{ color: 'var(--text-muted)' }}>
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
  )
}
