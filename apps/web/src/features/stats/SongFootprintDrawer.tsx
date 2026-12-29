import { useQuery } from '@tanstack/react-query'
import {
  Calendar,
  CheckCircle2,
  Clock,
  Disc3,
  Laptop,
  Play,
  SkipForward,
  Sparkles,
  X,
} from 'lucide-react'
import {
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { DrawerShell } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { formatListenedDuration, formatLocalDateTime } from './deviceIdentity'

export interface SongFootprintTarget {
  id: number
  title: string
  artist?: string | null
  album?: string | null
}

interface SongFootprintDrawerProps {
  target: SongFootprintTarget | null
  onClose: () => void
}

/**
 * 单曲听歌足迹抽屉：
 * 展示累计播放次数、完整听完次数、今年播放次数、相遇天数、首次/上次收听时间与设备、
 * 累计收听时长、完播率及完整单曲播放记录时间轴。
 *
 * # 参数
 * - `target`：当前查看的单曲信息（`null` 时关闭）
 * - `onClose`：关闭回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function SongFootprintDrawer({
  target,
  onClose,
}: SongFootprintDrawerProps) {
  const { data, isLoading, error } = useQuery({
    queryKey: ['song-stats', target?.id],
    enabled: target != null,
    queryFn: async () => {
      if (!target) return null
      const api = createApiClient()
      const resp = await api.GET('/api/stats/songs/{id}', {
        params: { path: { id: target.id }, query: { limit: 80 } },
      })
      return unwrapApiData(resp)
    },
  })

  return (
    <DrawerShell
      open={target != null}
      onClose={onClose}
      ariaLabel="单曲听歌足迹"
      widthClassName="w-[440px] max-w-[95vw]"
    >
      <div
        className="flex shrink-0 items-center justify-between gap-3 border-b px-4 py-3.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="flex min-w-0 items-center gap-3">
          {target && (
            <img
              src={buildSongArtworkUrl(target.id, 'thumb')}
              alt={target.title}
              className="h-10 w-10 shrink-0 rounded-lg object-cover"
              style={{ background: 'var(--bg-elevated)' }}
              onError={(e) => {
                e.currentTarget.style.display = 'none'
              }}
            />
          )}
          <div className="min-w-0">
            <h3 className="truncate text-sm font-semibold">
              {data?.title ?? target?.title ?? '单曲足迹'}
            </h3>
            <p
              className="truncate text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              {data?.artist || target?.artist || '未知艺人'}
              {data?.album || target?.album
                ? ` · ${data?.album || target?.album}`
                : ''}
            </p>
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="关闭单曲听歌足迹"
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 space-y-5 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-10 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在汇总这首歌的听歌足迹…
          </div>
        ) : error ? (
          <div className="rounded-lg border border-red-500/30 bg-red-500/10 p-3 text-xs text-red-500">
            加载单曲统计失败：
            {error instanceof Error ? error.message : String(error)}
          </div>
        ) : data ? (
          <>
            {/* 四大核心仪式感卡片 */}
            <div className="grid grid-cols-2 gap-2.5">
              <div
                className="rounded-xl border p-3"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div
                  className="flex items-center gap-1.5 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Play className="h-3.5 w-3.5" />
                  <span>累计有效播放</span>
                </div>
                <div className="font-mono-num mt-1 text-xl font-semibold">
                  {data.total_plays}
                  <span
                    className="ml-1 text-xs font-normal"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    次
                  </span>
                </div>
              </div>

              <div
                className="rounded-xl border p-3"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div
                  className="flex items-center gap-1.5 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <CheckCircle2 className="h-3.5 w-3.5" />
                  <span>完整听完</span>
                </div>
                <div className="font-mono-num mt-1 text-xl font-semibold">
                  {data.completed_plays}
                  <span
                    className="ml-1 text-xs font-normal"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    次 ({Math.round(data.completion_rate * 100)}%)
                  </span>
                </div>
              </div>

              <div
                className="rounded-xl border p-3"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div
                  className="flex items-center gap-1.5 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Calendar className="h-3.5 w-3.5" />
                  <span>今年收听</span>
                </div>
                <div className="font-mono-num mt-1 text-xl font-semibold">
                  {data.this_year_plays}
                  <span
                    className="ml-1 text-xs font-normal"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    次 · 完播 {data.this_year_completed_plays}
                  </span>
                </div>
              </div>

              <div
                className="rounded-xl border p-3"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div
                  className="flex items-center gap-1.5 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  <span>相遇天数</span>
                </div>
                <div className="font-mono-num mt-1 text-xl font-semibold">
                  {data.days_since_first_play != null
                    ? data.days_since_first_play
                    : '—'}
                  {data.days_since_first_play != null && (
                    <span
                      className="ml-1 text-xs font-normal"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      天
                    </span>
                  )}
                </div>
              </div>
            </div>

            {/* 记忆明细汇总 */}
            <div
              className="space-y-2 rounded-xl border p-3.5 text-xs"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="flex items-center justify-between gap-2">
                <span style={{ color: 'var(--text-muted)' }}>累计收听时长</span>
                <span className="font-mono-num font-medium">
                  {formatListenedDuration(data.total_listened_seconds)}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span style={{ color: 'var(--text-muted)' }}>首次相遇</span>
                <span className="truncate font-medium">
                  {data.first_played_at
                    ? `${formatLocalDateTime(data.first_played_at)}${data.first_played_device ? ` · ${data.first_played_device}` : ''}`
                    : '尚未记录有效播放'}
                </span>
              </div>
              <div className="flex items-center justify-between gap-2">
                <span style={{ color: 'var(--text-muted)' }}>上次收听</span>
                <span className="truncate font-medium">
                  {data.last_played_at
                    ? `${formatLocalDateTime(data.last_played_at)}${data.last_played_device ? ` · ${data.last_played_device}` : ''}`
                    : '—'}
                </span>
              </div>
              {data.last_played_context && (
                <div className="flex items-center justify-between gap-2">
                  <span style={{ color: 'var(--text-muted)' }}>上次来源</span>
                  <span className="truncate font-medium">
                    {data.last_played_context}
                  </span>
                </div>
              )}
              <div className="flex items-center justify-between gap-2">
                <span style={{ color: 'var(--text-muted)' }}>
                  近 30 天 / 跳过
                </span>
                <span className="font-mono-num font-medium">
                  近 30 天 {data.last_30d_plays} 次 · 跳过 {data.skip_count} 次
                </span>
              </div>
            </div>

            {/* 完整播放记录时间轴 */}
            <div>
              <div className="mb-2 flex items-center justify-between">
                <h4
                  className="text-xs font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  播放记录时间轴 ({data.events.length})
                </h4>
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  按时间倒序
                </span>
              </div>

              {data.events.length === 0 ? (
                <div
                  className="rounded-xl border px-4 py-8 text-center text-xs"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  <Disc3 className="mx-auto mb-2 h-6 w-6 opacity-45" />
                  还没有这首歌的收听足迹，播放一会就会自动记录下来。
                </div>
              ) : (
                <div className="space-y-2">
                  {data.events.map((ev) => (
                    <div
                      key={ev.id}
                      className="rounded-xl border px-3 py-2.5 text-xs"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-mono-num font-medium">
                          {formatLocalDateTime(ev.started_at)}
                        </span>
                        <span
                          className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium"
                          style={{
                            background: ev.completed
                              ? 'var(--signal-exclusive-soft)'
                              : ev.skipped
                                ? 'var(--bg-elevated)'
                                : 'var(--accent-soft)',
                            color: ev.completed
                              ? 'var(--signal-exclusive)'
                              : ev.skipped
                                ? 'var(--text-muted)'
                                : 'var(--accent-primary)',
                          }}
                        >
                          {ev.completed ? (
                            <>
                              <CheckCircle2 className="h-3 w-3" />
                              完整听完
                            </>
                          ) : ev.skipped ? (
                            <>
                              <SkipForward className="h-3 w-3" />
                              跳过
                            </>
                          ) : (
                            <>
                              <Clock className="h-3 w-3" />
                              有效收听
                            </>
                          )}
                        </span>
                      </div>

                      <div
                        className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <span className="font-mono-num">
                          收听 {formatDuration(ev.listened_seconds)}
                          {ev.track_duration_seconds
                            ? ` / ${formatDuration(ev.track_duration_seconds)}`
                            : ''}
                        </span>
                        <span className="inline-flex items-center gap-1">
                          <Laptop className="h-3 w-3" />
                          {ev.device_name}
                        </span>
                        {ev.context_label && (
                          <span className="truncate">{ev.context_label}</span>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </>
        ) : null}
      </div>
    </DrawerShell>
  )
}
