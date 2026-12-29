import { Play, Trash2, X } from 'lucide-react'
import { formatDuration } from '../../lib/format'
import { usePlayerStore } from './playerStore'

/**
 * 右侧滑出「当前播放列表」抽屉：展示当前正在按顺序播放的列表来源、曲目清单与快速切歌/移除。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function PlaylistDrawer() {
  const open = usePlayerStore((s) => s.playlistDrawerOpen)
  const playlistLabel = usePlayerStore((s) => s.playlistLabel)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const selectIndex = usePlayerStore((s) => s.selectIndex)
  const removeAt = usePlayerStore((s) => s.removeAt)
  const clearPlaylist = usePlayerStore((s) => s.clearPlaylist)
  const setOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)

  if (!open) return null

  return (
    <aside
      className="fixed top-[52px] right-0 bottom-[76px] z-40 flex w-96 max-w-[92vw] flex-col border-l"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-strong)',
        boxShadow: 'var(--shadow-overlay)',
      }}
      aria-label="当前播放列表"
    >
      <div
        className="flex items-center justify-between border-b px-4 py-3"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="min-w-0">
          <div className="truncate font-semibold">当前播放列表</div>
          <div
            className="truncate text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            来自「{playlistLabel}」· 共 {tracks.length} 首
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          {tracks.length > 0 && (
            <button
              type="button"
              onClick={clearPlaylist}
              className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              清空
            </button>
          )}
          <button
            type="button"
            onClick={() => setOpen(false)}
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
            aria-label="关闭播放列表"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div className="flex-1 space-y-1 overflow-y-auto p-3">
        {tracks.length === 0 ? (
          <div
            className="py-12 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            当前播放列表为空，在曲库或歌单点击任意曲目即自动生成播放列表
          </div>
        ) : (
          tracks.map((track, idx) => {
            const active = idx === currentIndex
            return (
              <div
                key={`${track.id}-${track.title}`}
                className="group flex items-center justify-between gap-2 rounded-md border px-3 py-2 transition"
                style={{
                  background: active
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                  borderColor: active
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                }}
              >
                <button
                  type="button"
                  onClick={() => selectIndex(idx)}
                  className="min-w-0 flex-1 text-left"
                >
                  <div
                    className="flex items-center gap-1.5 truncate font-medium"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-primary)',
                    }}
                  >
                    {active && (
                      <Play className="h-3 w-3 shrink-0 fill-current" />
                    )}
                    <span className="truncate">{track.title}</span>
                  </div>
                  <div
                    className="truncate text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {track.artist || '未知艺人'}
                  </div>
                </button>
                <div className="flex shrink-0 items-center gap-2">
                  <span
                    className="font-mono-num text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {formatDuration(track.durationSeconds)}
                  </span>
                  <button
                    type="button"
                    onClick={() => removeAt(idx)}
                    className="rounded p-1 opacity-0 transition hover:bg-[var(--bg-hover)] group-hover:opacity-100"
                    style={{ color: 'var(--text-secondary)' }}
                    aria-label={`从当前播放列表移出 ${track.title}`}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            )
          })
        )}
      </div>
    </aside>
  )
}
