import { useQuery } from '@tanstack/react-query'
import {
  BarChart3,
  CheckCircle2,
  ChevronDown,
  ChevronUp,
  Clock,
  Compass,
  Play,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { formatListenedDuration, formatLocalDateTime } from './deviceIdentity'
import type { SongFootprintTarget } from './SongFootprintDrawer'

interface ContextStatsStripProps {
  contextKind: 'playlist' | 'folder' | 'album'
  contextKey: string
  songIds: number[]
  onInspectSong?: (target: SongFootprintTarget) => void
}

/**
 * 歌单 / 文件夹 / 专辑详情页头部统计条：
 * 展示累计播放、完整听完次数、累计时长、探索度进度条与可展开的「本列表最常听 Top 5」。
 *
 * # 参数
 * - `contextKind`：来源类型（`playlist` / `folder` / `album`）
 * - `contextKey`：来源键
 * - `songIds`：当前列表全部曲目 ID
 * - `onInspectSong`：点击 Top 曲目打开单曲足迹抽屉的回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function ContextStatsStrip({
  contextKind,
  contextKey,
  songIds,
  onInspectSong,
}: ContextStatsStripProps) {
  const [expanded, setExpanded] = useState(false)
  const idsSignature = useMemo(
    () => `${songIds.length}:${songIds.slice(0, 8).join(',')}`,
    [songIds],
  )

  const { data } = useQuery({
    queryKey: ['context-stats', contextKind, contextKey, idsSignature],
    enabled: songIds.length > 0,
    staleTime: 15_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/stats/context', {
        body: {
          context_kind: contextKind,
          context_key: contextKey,
          song_ids: songIds,
        },
      })
      return unwrapApiData(resp)
    },
  })

  if (!data) return null

  const explorePct =
    data.total_tracks > 0
      ? Math.round((data.heard_tracks / data.total_tracks) * 100)
      : 0

  return (
    <div
      className="rounded-xl border px-3.5 py-2.5 text-xs"
      style={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5">
          <span
            className="inline-flex items-center gap-1.5 font-medium"
            style={{ color: 'var(--text-primary)' }}
          >
            <BarChart3
              className="h-3.5 w-3.5"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>收听统计</span>
          </span>

          <span
            className="inline-flex items-center gap-1"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Play className="h-3 w-3" />
            <span>
              播放{' '}
              <strong className="font-mono-num text-[var(--text-primary)]">
                {data.total_plays}
              </strong>{' '}
              次
            </span>
          </span>

          <span
            className="inline-flex items-center gap-1"
            style={{ color: 'var(--text-secondary)' }}
          >
            <CheckCircle2 className="h-3 w-3" />
            <span>
              完播{' '}
              <strong className="font-mono-num text-[var(--text-primary)]">
                {data.completed_plays}
              </strong>{' '}
              次
            </span>
          </span>

          <span
            className="inline-flex items-center gap-1"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Clock className="h-3 w-3" />
            <span>{formatListenedDuration(data.total_listened_seconds)}</span>
          </span>

          <span
            className="inline-flex items-center gap-1.5"
            style={{ color: 'var(--text-secondary)' }}
          >
            <Compass className="h-3 w-3" />
            <span>
              探索度{' '}
              <strong className="font-mono-num text-[var(--text-primary)]">
                {data.heard_tracks}/{data.total_tracks}
              </strong>{' '}
              ({explorePct}%)
            </span>
            <span
              className="inline-block h-1.5 w-16 overflow-hidden rounded-full"
              style={{ background: 'var(--border-subtle)' }}
            >
              <span
                className="block h-full rounded-full transition-all"
                style={{
                  width: `${explorePct}%`,
                  background: 'var(--accent-primary)',
                }}
              />
            </span>
          </span>

          {data.last_played_at && (
            <span
              className="hidden text-[11px] xl:inline"
              style={{ color: 'var(--text-muted)' }}
            >
              上次收听 {formatLocalDateTime(data.last_played_at)}
            </span>
          )}
        </div>

        {data.top_tracks.length > 0 && (
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="inline-flex items-center gap-1 rounded-md px-2 py-0.5 text-[11px] font-medium hover:bg-[var(--bg-hover)]"
            style={{ color: 'var(--accent-primary)' }}
          >
            <span>最常听 Top {data.top_tracks.length}</span>
            {expanded ? (
              <ChevronUp className="h-3.5 w-3.5" />
            ) : (
              <ChevronDown className="h-3.5 w-3.5" />
            )}
          </button>
        )}
      </div>

      {expanded && data.top_tracks.length > 0 && (
        <div
          className="mt-2.5 grid grid-cols-1 gap-1.5 border-t pt-2.5 sm:grid-cols-2 lg:grid-cols-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          {data.top_tracks.map((song, idx) => (
            <button
              key={`${song.song_id ?? song.title}`}
              type="button"
              onClick={() => {
                if (song.song_id && onInspectSong) {
                  onInspectSong({
                    id: song.song_id,
                    title: song.title,
                    artist: song.artist,
                    album: song.album,
                  })
                }
              }}
              className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 text-left transition hover:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="min-w-0">
                <div className="truncate text-[11.5px] font-medium">
                  <span
                    className="font-mono-num mr-1.5 text-[10px]"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    #{idx + 1}
                  </span>
                  {song.title}
                </div>
                <div
                  className="truncate text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {song.artist || '未知艺人'}
                </div>
              </div>
              <div className="font-mono-num shrink-0 text-right text-[10.5px]">
                <div className="font-semibold">{song.play_count} 次</div>
                <div style={{ color: 'var(--text-muted)' }}>
                  完播 {song.completed_plays}
                </div>
              </div>
            </button>
          ))}
        </div>
      )}
    </div>
  )
}
