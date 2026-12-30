import { useVirtualizer } from '@tanstack/react-virtual'
import { Play, Trash2, X } from 'lucide-react'
import { useEffect, useRef } from 'react'
import { DrawerShell } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { usePlayerStore } from './playerStore'

/**
 * 右侧滑出「当前播放列表」抽屉：基于 `@tanstack/react-virtual` 虚拟滚动展示当前播放列表（支持数千首曲目无卡顿），支持快速切歌与移除。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function PlaylistDrawer() {
  const open = usePlayerStore((s) => s.playlistDrawerOpen)
  const immersiveOpen = usePlayerStore((s) => s.immersiveOpen)
  const playlistLabel = usePlayerStore((s) => s.playlistLabel)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const selectIndex = usePlayerStore((s) => s.selectIndex)
  const removeAt = usePlayerStore((s) => s.removeAt)
  const clearPlaylist = usePlayerStore((s) => s.clearPlaylist)
  const setOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)

  const scrollContainerRef = useRef<HTMLDivElement | null>(null)
  const rowVirtualizer = useVirtualizer({
    count: tracks.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 56,
    getItemKey: (index) => `${tracks[index]?.id ?? 'idx'}-${index}`,
    overscan: 24,
  })

  // 打开抽屉时自动滚动到当前正在播放的曲目附近，方便在数千首列表中快速定位
  useEffect(() => {
    if (!open || currentIndex < 0 || currentIndex >= tracks.length) return
    rowVirtualizer.scrollToIndex(currentIndex, { align: 'center' })
  }, [open, currentIndex, tracks.length, rowVirtualizer])

  const virtualRows = rowVirtualizer.getVirtualItems()

  return (
    <DrawerShell
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel="当前播放列表"
      widthClassName="w-96 max-w-[92vw]"
      backdropBlur={!immersiveOpen}
    >
      <div
        className="flex items-center justify-between border-b px-4 py-3"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="min-w-0">
          <div className="truncate font-semibold">当前播放列表</div>
          <div
            className="truncate text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            来自「{playlistLabel}」· 共 {tracks.length} 首
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {tracks.length > 0 && (
            <button
              type="button"
              onClick={clearPlaylist}
              title="清空当前播放列表"
              aria-label="清空当前播放列表"
              className="melo-pressable inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-[var(--bg-hover)] hover:text-red-500"
              style={{
                color: 'var(--text-secondary)',
              }}
            >
              <Trash2 className="h-3.5 w-3.5" />
            </button>
          )}
          <button
            type="button"
            onClick={() => setOpen(false)}
            className="inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
            aria-label="关闭播放列表"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div
        ref={scrollContainerRef}
        className="flex-1 overflow-y-auto p-3"
        style={{
          contain: 'layout style paint',
          willChange: 'scroll-position',
        }}
      >
        {tracks.length === 0 ? (
          <div
            className="py-12 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            当前播放列表为空，在曲库或歌单点击任意曲目即自动生成播放列表
          </div>
        ) : (
          <div
            className="relative w-full"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          >
            {virtualRows.map((vRow) => {
              const track = tracks[vRow.index]
              if (!track) return null
              const idx = vRow.index
              const active = idx === currentIndex
              return (
                <div
                  key={`${track.id}-${idx}`}
                  className="absolute left-0 right-0 pb-1.5"
                  style={{
                    transform: `translateY(${vRow.start}px)`,
                    height: `${vRow.size}px`,
                    contain: 'layout style paint',
                  }}
                >
                  <div
                    className="group flex h-full items-center justify-between gap-2 rounded-md border px-3 py-1.5 transition-colors"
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
                        className="truncate text-xs"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {track.artist || '未知艺人'}
                      </div>
                    </button>
                    <div className="flex shrink-0 items-center gap-2">
                      <span
                        className="font-mono-num text-xs"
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
                </div>
              )
            })}
          </div>
        )}
      </div>
    </DrawerShell>
  )
}
