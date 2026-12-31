import { useVirtualizer } from '@tanstack/react-virtual'
import { LocateFixed, Play, Search, Trash2, X } from 'lucide-react'
import { memo, useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { DrawerShell } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { notifyHeavyScrollActivity } from './audioAnalyser'
import { type PlayableTrack, usePlayerStore } from './playerStore'

const CLEAR_CONFIRM_TIMEOUT_MS = 3000
const FILTER_VISIBLE_THRESHOLD = 8

interface PlaylistTrackRowProps {
  track: PlayableTrack
  index: number
  active: boolean
  start: number
  size: number
  onSelect: (index: number) => void
  onRemove: (index: number) => void
}

/**
 * 记忆化播放列表单行：虚拟列表高速滚动时，已在视口内且状态未变的行跳过 React diff，显著降低主线程负载。
 */
const PlaylistTrackRow = memo(function PlaylistTrackRow({
  track,
  index,
  active,
  start,
  size,
  onSelect,
  onRemove,
}: PlaylistTrackRowProps) {
  return (
    <div
      className="absolute right-0 left-0 pb-1.5"
      style={{
        transform: `translateY(${start}px)`,
        height: `${size}px`,
      }}
    >
      <div
        className="group flex h-full items-center justify-between gap-2 rounded-md border px-3 py-1.5"
        style={{
          background: active ? 'var(--accent-soft)' : 'var(--bg-elevated)',
          borderColor: active
            ? 'var(--accent-primary)'
            : 'var(--border-subtle)',
        }}
      >
        <button
          type="button"
          onClick={() => onSelect(index)}
          className="min-w-0 flex-1 text-left"
        >
          <div
            className="flex items-center gap-1.5 truncate font-medium"
            style={{
              color: active ? 'var(--accent-primary)' : 'var(--text-primary)',
            }}
          >
            {active && <Play className="h-3 w-3 shrink-0 fill-current" />}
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
            onClick={() => onRemove(index)}
            className="rounded p-1 opacity-0 hover:bg-[var(--bg-hover)] group-hover:opacity-100"
            style={{ color: 'var(--text-secondary)' }}
            aria-label={`从当前播放列表移出 ${track.title}`}
          >
            <Trash2 className="h-3.5 w-3.5" />
          </button>
        </div>
      </div>
    </div>
  )
})

interface IndexedTrack {
  track: PlayableTrack
  originalIndex: number
}

/**
 * 右侧滑出「当前播放列表」抽屉：
 * - 基于 `@tanstack/react-virtual` 虚拟滚动展示数千首曲目无卡顿；
 * - 清空队列采用 3 秒二次确认防误触；
 * - 队列曲目较多时提供按歌名/艺人实时筛选，并支持一键定位当前正在播放的曲目。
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

  const [filterText, setFilterText] = useState('')
  const [confirmClear, setConfirmClear] = useState(false)
  const confirmClearTimerRef = useRef<number | null>(null)
  const scrollContainerRef = useRef<HTMLDivElement | null>(null)

  // 关闭抽屉时重置筛选与确认态，避免下次打开残留状态
  useEffect(() => {
    if (!open) {
      setFilterText('')
      setConfirmClear(false)
      if (confirmClearTimerRef.current != null) {
        window.clearTimeout(confirmClearTimerRef.current)
        confirmClearTimerRef.current = null
      }
    }
  }, [open])

  useEffect(() => {
    return () => {
      if (confirmClearTimerRef.current != null) {
        window.clearTimeout(confirmClearTimerRef.current)
      }
    }
  }, [])

  const trimmedFilter = filterText.trim().toLowerCase()
  const visibleEntries = useMemo<IndexedTrack[]>(() => {
    if (!trimmedFilter) {
      return tracks.map((track, originalIndex) => ({ track, originalIndex }))
    }
    const result: IndexedTrack[] = []
    for (let i = 0; i < tracks.length; i += 1) {
      const track = tracks[i]
      if (!track) continue
      const haystack =
        `${track.title} ${track.artist ?? ''} ${track.album ?? ''}`.toLowerCase()
      if (haystack.includes(trimmedFilter)) {
        result.push({ track, originalIndex: i })
      }
    }
    return result
  }, [tracks, trimmedFilter])

  const rowVirtualizer = useVirtualizer({
    count: visibleEntries.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: () => 56,
    getItemKey: (index) => {
      const item = visibleEntries[index]
      return `${item?.track.id ?? 'idx'}-${item?.originalIndex ?? index}`
    },
    overscan: 6,
  })

  const handleScroll = useCallback(() => {
    notifyHeavyScrollActivity(180)
  }, [])

  const scrollToCurrentTrack = useCallback(() => {
    if (currentIndex < 0 || currentIndex >= tracks.length) return
    if (trimmedFilter) {
      setFilterText('')
      window.setTimeout(() => {
        rowVirtualizer.scrollToIndex(currentIndex, { align: 'center' })
      }, 0)
      return
    }
    rowVirtualizer.scrollToIndex(currentIndex, { align: 'center' })
  }, [currentIndex, tracks.length, trimmedFilter, rowVirtualizer])

  // 打开抽屉时自动滚动到当前正在播放的曲目附近，方便在数千首列表中快速定位
  useEffect(() => {
    if (
      !open ||
      trimmedFilter ||
      currentIndex < 0 ||
      currentIndex >= tracks.length
    ) {
      return
    }
    rowVirtualizer.scrollToIndex(currentIndex, { align: 'center' })
  }, [open, trimmedFilter, currentIndex, tracks.length, rowVirtualizer])

  const handleClearClick = () => {
    if (!confirmClear) {
      setConfirmClear(true)
      if (confirmClearTimerRef.current != null) {
        window.clearTimeout(confirmClearTimerRef.current)
      }
      confirmClearTimerRef.current = window.setTimeout(() => {
        setConfirmClear(false)
        confirmClearTimerRef.current = null
      }, CLEAR_CONFIRM_TIMEOUT_MS)
      return
    }
    if (confirmClearTimerRef.current != null) {
      window.clearTimeout(confirmClearTimerRef.current)
      confirmClearTimerRef.current = null
    }
    setConfirmClear(false)
    setFilterText('')
    clearPlaylist()
  }

  const virtualRows = rowVirtualizer.getVirtualItems()
  const showFilterBar =
    tracks.length >= FILTER_VISIBLE_THRESHOLD || filterText.length > 0

  return (
    <DrawerShell
      open={open}
      onClose={() => setOpen(false)}
      ariaLabel="当前播放列表"
      widthClassName="w-96 max-w-[92vw]"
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
            {trimmedFilter ? `（命中 ${visibleEntries.length} 首）` : ''}
          </div>
        </div>
        <div className="flex shrink-0 items-center gap-1">
          {tracks.length > 0 && currentIndex >= 0 && (
            <button
              type="button"
              onClick={scrollToCurrentTrack}
              title="定位当前正在播放的曲目"
              aria-label="定位当前正在播放的曲目"
              className="melo-pressable inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-[var(--bg-hover)] hover:text-[var(--accent-primary)]"
              style={{ color: 'var(--text-secondary)' }}
            >
              <LocateFixed className="h-3.5 w-3.5" />
            </button>
          )}
          {tracks.length > 0 && (
            <button
              type="button"
              onClick={handleClearClick}
              title={
                confirmClear
                  ? '再次点击以确认清空当前播放列表'
                  : '清空当前播放列表'
              }
              aria-label={
                confirmClear ? '确认清空当前播放列表' : '清空当前播放列表'
              }
              className={`melo-pressable inline-flex h-7 shrink-0 items-center justify-center gap-1 rounded-md transition ${
                confirmClear
                  ? 'bg-red-500 px-2 text-[11px] font-medium text-white hover:bg-red-600'
                  : 'w-7 hover:bg-[var(--bg-hover)] hover:text-red-500'
              }`}
              style={
                confirmClear ? undefined : { color: 'var(--text-secondary)' }
              }
            >
              <Trash2 className="h-3.5 w-3.5" />
              {confirmClear && <span>确认清空</span>}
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

      {showFilterBar && (
        <div
          className="border-b px-3 py-2"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="relative flex items-center">
            <Search
              className="pointer-events-none absolute left-2.5 h-3.5 w-3.5"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="search"
              value={filterText}
              onChange={(e) => setFilterText(e.target.value)}
              placeholder="筛选队列内的歌名或艺人…"
              aria-label="筛选当前播放列表"
              className="h-8 w-full rounded-md border pr-7 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            {filterText && (
              <button
                type="button"
                onClick={() => setFilterText('')}
                aria-label="清除队列筛选"
                className="absolute right-1.5 inline-flex h-5 w-5 items-center justify-center rounded hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>
        </div>
      )}

      <div
        ref={scrollContainerRef}
        onScroll={handleScroll}
        className="flex-1 overflow-y-auto p-3"
        style={{
          contain: 'strict',
        }}
      >
        {tracks.length === 0 ? (
          <div
            className="py-12 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            当前播放列表为空，在曲库或歌单点击任意曲目即自动生成播放列表
          </div>
        ) : visibleEntries.length === 0 ? (
          <div
            className="py-12 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            队列中没有匹配「{filterText.trim()}」的曲目
          </div>
        ) : (
          <div
            className="relative w-full"
            style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
          >
            {virtualRows.map((vRow) => {
              const entry = visibleEntries[vRow.index]
              if (!entry) return null
              const { track, originalIndex } = entry
              return (
                <PlaylistTrackRow
                  key={`${track.id}-${originalIndex}`}
                  track={track}
                  index={originalIndex}
                  active={originalIndex === currentIndex}
                  start={vRow.start}
                  size={vRow.size}
                  onSelect={selectIndex}
                  onRemove={removeAt}
                />
              )
            })}
          </div>
        )}
      </div>
    </DrawerShell>
  )
}
