import { useQuery } from '@tanstack/react-query'
import {
  BarChart3,
  Calendar,
  CheckCircle2,
  Clock,
  Disc3,
  HelpCircle,
  Laptop,
  ListMusic,
  Play,
  SkipForward,
  User,
} from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { MotionTabIndicator } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import { formatListenedDuration, formatLocalDateTime } from './deviceIdentity'
import type { SongFootprintTarget } from './SongFootprintDrawer'

type RangeOption = '7d' | '30d' | 'year' | 'all'

const RANGE_OPTIONS: readonly { id: RangeOption; label: string }[] = [
  { id: '7d', label: '近 7 天' },
  { id: '30d', label: '近 30 天' },
  { id: 'year', label: '今年' },
  { id: 'all', label: '全部历史' },
]

interface ListeningStatsViewProps {
  onInspectSong: (target: SongFootprintTarget) => void
}

/**
 * 全局「听歌足迹与统计」视图：
 * 支持近 7 天 / 近 30 天 / 今年 / 全部时间窗，展示核心收听指标、最常听单曲 Top 10、
 * 最爱艺人、常听歌单/专辑、设备分布与完整最近播放时间轴。
 *
 * # 参数
 * - `onInspectSong`：点击任意曲目查看单曲听歌足迹抽屉
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ListeningStatsView({ onInspectSong }: ListeningStatsViewProps) {
  const [range, setRange] = useState<RangeOption>('year')
  const playFromList = usePlayerStore((s) => s.playFromList)

  const { data, isLoading, error } = useQuery({
    queryKey: ['listening-overview', range],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/stats/overview', {
        params: { query: { range, recent_limit: 40 } },
      })
      return unwrapApiData(resp)
    },
  })

  return (
    <div className="melo-view-enter mx-auto flex h-full w-full max-w-[1180px] flex-col gap-5 overflow-y-auto px-5 py-4">
      {/* Header & Time Range Switcher */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div className="flex items-center gap-2">
          <h2 className="flex items-center gap-2 text-lg font-semibold">
            <BarChart3
              className="h-5 w-5"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>听歌足迹与统计</span>
          </h2>
          <span
            className="inline-flex cursor-help items-center justify-center rounded-full p-1 transition hover:bg-[var(--bg-hover)]"
            style={{ color: 'var(--text-muted)' }}
            title="统计口径：有效播放 ≥ 30 秒或 50% 曲长；完整听完 ≥ 85% 或自然播完；播放中每 30 秒及暂停/切歌时自动刷新。"
          >
            <HelpCircle className="h-3.5 w-3.5" />
          </span>
        </div>

        <div
          className="inline-flex items-center rounded-lg border p-0.5"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {RANGE_OPTIONS.map((opt) => {
            const active = range === opt.id
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() => setRange(opt.id)}
                className="relative rounded-md px-3 py-1 text-xs font-medium transition-colors"
                style={{
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                {active && (
                  <MotionTabIndicator
                    layoutId="listening-stats-range"
                    className="rounded-md"
                    style={{
                      background: 'var(--bg-surface)',
                      boxShadow: 'var(--shadow-xs)',
                    }}
                  />
                )}
                <span className="relative z-10">{opt.label}</span>
              </button>
            )
          })}
        </div>
      </div>

      {isLoading ? (
        <div
          className="py-16 text-center text-sm"
          style={{ color: 'var(--text-muted)' }}
        >
          正在汇总你的听歌足迹…
        </div>
      ) : error ? (
        <div className="rounded-xl border border-red-500/30 bg-red-500/10 p-4 text-xs text-red-500">
          读取听歌统计失败：
          {error instanceof Error ? error.message : String(error)}
        </div>
      ) : data ? (
        <>
          {/* KPI 指标栏 */}
          <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
            {[
              {
                label: '有效播放',
                value: `${data.total_plays}`,
                unit: '次',
                icon: Play,
              },
              {
                label: '完整听完',
                value: `${data.completed_plays}`,
                unit:
                  data.total_plays > 0
                    ? `次 (${Math.round((data.completed_plays / data.total_plays) * 100)}%)`
                    : '次',
                icon: CheckCircle2,
              },
              {
                label: '累计听歌时长',
                value: formatListenedDuration(data.total_listened_seconds),
                unit: '',
                icon: Clock,
              },
              {
                label: '听过曲目',
                value: `${data.unique_songs}`,
                unit: '首',
                icon: Disc3,
              },
              {
                label: '活跃听歌天数',
                value: `${data.active_days}`,
                unit: '天',
                icon: Calendar,
              },
            ].map((card) => {
              const Icon = card.icon
              return (
                <div
                  key={card.label}
                  className="rounded-xl border p-3.5"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div
                    className="flex items-center gap-1.5 text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <Icon className="h-3.5 w-3.5" />
                    <span>{card.label}</span>
                  </div>
                  <div className="font-mono-num mt-1.5 truncate text-lg font-semibold">
                    {card.value}
                    {card.unit && (
                      <span
                        className="ml-1 text-xs font-normal"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {card.unit}
                      </span>
                    )}
                  </div>
                </div>
              )
            })}
          </div>

          {/* 排行主网格 */}
          <div className="grid grid-cols-1 gap-4 lg:grid-cols-[1.35fr_1fr]">
            {/* Top 10 单曲 */}
            <div
              className="rounded-xl border p-4"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="mb-3 flex items-center justify-between">
                <h3 className="text-sm font-semibold">最常听单曲 Top 10</h3>
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  点击查看单曲足迹
                </span>
              </div>

              {data.top_songs.length === 0 ? (
                <div
                  className="py-10 text-center text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  该时间段内暂无有效播放记录，听完几首歌后这里就会亮起来。
                </div>
              ) : (
                <div className="space-y-1.5">
                  {data.top_songs.map((song, idx) => (
                    <div
                      key={`${song.song_id ?? song.title}`}
                      className="flex items-center justify-between gap-3 rounded-lg border px-3 py-2 transition hover:border-[var(--accent-primary)]"
                      style={{
                        background: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <button
                        type="button"
                        onClick={() => {
                          if (song.song_id) {
                            onInspectSong({
                              id: song.song_id,
                              title: song.title,
                              artist: song.artist,
                              album: song.album,
                            })
                          }
                        }}
                        className="flex min-w-0 flex-1 items-center gap-3 text-left"
                      >
                        <span
                          className="font-mono-num w-5 text-center text-xs font-semibold"
                          style={{
                            color:
                              idx < 3
                                ? 'var(--accent-primary)'
                                : 'var(--text-muted)',
                          }}
                        >
                          {idx + 1}
                        </span>
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-xs font-semibold">
                            {song.title}
                          </div>
                          <div
                            className="truncate text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {song.artist || '未知艺人'}
                            {song.album ? ` · ${song.album}` : ''}
                          </div>
                        </div>
                      </button>

                      <div className="flex shrink-0 items-center gap-3">
                        <div className="font-mono-num text-right text-[11px]">
                          <div className="font-semibold">
                            {song.play_count} 次
                          </div>
                          <div style={{ color: 'var(--text-muted)' }}>
                            完播 {song.completed_plays} ·{' '}
                            {formatListenedDuration(
                              song.total_listened_seconds,
                            )}
                          </div>
                        </div>
                        {song.song_id && (
                          <button
                            type="button"
                            onClick={() => {
                              const playable = data.top_songs
                                .filter((s) => s.song_id != null)
                                .map((s) => ({
                                  id: s.song_id as number,
                                  title: s.title,
                                  artist: s.artist || '未知艺人',
                                  album: s.album ?? null,
                                }))
                              const startIdx = playable.findIndex(
                                (p) => p.id === song.song_id,
                              )
                              if (startIdx >= 0) {
                                playFromList(playable, startIdx, '最常听榜单', {
                                  kind: 'stats',
                                  key: `stats:top:${range}`,
                                })
                              }
                            }}
                            title="从这里开始播放"
                            className="rounded-md p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{ color: 'var(--accent-primary)' }}
                          >
                            <Play className="h-3.5 w-3.5" />
                          </button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>

            {/* 右侧：艺人 + 来源歌单 + 设备分布 */}
            <div className="space-y-4">
              {/* 最爱艺人 */}
              <div
                className="rounded-xl border p-4"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <h3 className="mb-2.5 flex items-center gap-1.5 text-sm font-semibold">
                  <User
                    className="h-4 w-4"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                  <span>最常听艺人</span>
                </h3>
                {data.top_artists.length === 0 ? (
                  <p
                    className="py-4 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    暂无数据
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {data.top_artists.map((artist) => (
                      <div
                        key={artist.artist}
                        className="flex items-center justify-between gap-2 text-xs"
                      >
                        <span className="truncate font-medium">
                          {artist.artist}
                        </span>
                        <span
                          className="font-mono-num shrink-0 text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {artist.play_count} 次 ·{' '}
                          {formatListenedDuration(
                            artist.total_listened_seconds,
                          )}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* 常听歌单与来源 */}
              <div
                className="rounded-xl border p-4"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <h3 className="mb-2.5 flex items-center gap-1.5 text-sm font-semibold">
                  <ListMusic
                    className="h-4 w-4"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                  <span>常听歌单与来源</span>
                </h3>
                {data.top_contexts.length === 0 ? (
                  <p
                    className="py-4 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    暂无数据
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {data.top_contexts.map((ctx) => (
                      <div
                        key={`${ctx.context_kind}:${ctx.context_key ?? ctx.context_label}`}
                        className="flex items-center justify-between gap-2 text-xs"
                      >
                        <span className="truncate font-medium">
                          {ctx.context_label}
                        </span>
                        <span
                          className="font-mono-num shrink-0 text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {ctx.play_count} 次 ·{' '}
                          {formatListenedDuration(ctx.total_listened_seconds)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>

              {/* 设备收听分布 */}
              <div
                className="rounded-xl border p-4"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <h3 className="mb-2.5 flex items-center gap-1.5 text-sm font-semibold">
                  <Laptop
                    className="h-4 w-4"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                  <span>收听设备分布</span>
                </h3>
                {data.devices.length === 0 ? (
                  <p
                    className="py-4 text-center text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    暂无数据
                  </p>
                ) : (
                  <div className="space-y-2">
                    {data.devices.map((dev) => (
                      <div
                        key={dev.device_id ?? dev.device_name}
                        className="flex items-center justify-between gap-2 text-xs"
                      >
                        <span className="truncate font-medium">
                          {dev.device_name}
                        </span>
                        <span
                          className="font-mono-num shrink-0 text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {dev.play_count} 次 ·{' '}
                          {formatListenedDuration(dev.total_listened_seconds)}
                        </span>
                      </div>
                    ))}
                  </div>
                )}
              </div>
            </div>
          </div>

          {/* 最近播放完整时间轴 */}
          <div
            className="rounded-xl border p-4"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="mb-3 flex items-center justify-between">
              <h3 className="text-sm font-semibold">最近播放记录时间轴</h3>
              <span
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                最新 {data.recent_events.length} 条
              </span>
            </div>

            {data.recent_events.length === 0 ? (
              <div
                className="py-8 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                还没有播放流水记录。
              </div>
            ) : (
              <div className="divide-y divide-[var(--border-subtle)]">
                {data.recent_events.map((ev) => (
                  <button
                    key={ev.id}
                    type="button"
                    onClick={() => {
                      if (ev.song_id) {
                        onInspectSong({
                          id: ev.song_id,
                          title: ev.song_title,
                          artist: ev.song_artist,
                          album: ev.song_album,
                        })
                      }
                    }}
                    className="flex w-full flex-wrap items-center justify-between gap-2 py-2.5 text-left text-xs transition hover:bg-[var(--bg-hover)]"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-medium">
                        {ev.song_title}
                        <span
                          className="ml-2 font-normal"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {ev.song_artist || '未知艺人'}
                        </span>
                      </div>
                      <div
                        className="mt-0.5 flex flex-wrap items-center gap-x-3 text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <span className="font-mono-num">
                          {formatLocalDateTime(ev.started_at)}
                        </span>
                        <span>收听 {formatDuration(ev.listened_seconds)}</span>
                        <span>{ev.device_name}</span>
                        {ev.context_label && <span>{ev.context_label}</span>}
                      </div>
                    </div>

                    <span
                      className="inline-flex shrink-0 items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium"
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
                        '有效播放'
                      )}
                    </span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </>
      ) : null}
    </div>
  )
}
