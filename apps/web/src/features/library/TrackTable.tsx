import { useVirtualizer } from '@tanstack/react-virtual'
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
  BarChart3,
  ChevronRight,
  ChevronsDownUp,
  ChevronsUpDown,
  Disc3,
  List,
  ListPlus,
  Pause,
  Play,
  Tag,
  UserRound,
} from 'lucide-react'
import { useEffect, useId, useMemo, useRef } from 'react'
import {
  buildSongArtworkUrl,
  type LyricsMatchSnippet,
  type SortOrder,
  type TrackSortBy,
} from '../../api/client'
import {
  MotionTabIndicator,
  PlayingEqualizer,
} from '../../components/MotionPrimitives'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { type PlayableTrack, usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from './PreferenceControls'
import { formatTotalDuration } from './playlistWallLayout'
import { splitHighlightedSnippet } from './recognizeUtils'
import type { TagEditTarget } from './TagEditorDrawer'
import { buildGroupedTrackRows, type TrackGroupMode } from './trackGrouping'
import { formatTrackDate, TRACK_SORT_OPTIONS } from './useViewSortPreference'

/** 统一曲目表格可渲染的标准曲目行结构。 */
export interface TrackTableRow {
  id: number
  title: string
  artist?: string | null
  album?: string | null
  duration_seconds?: number | null
  lyrics_source_kind?: string | null
  is_favorite?: boolean
  rating?: number
  added_at?: string | null
  file_mtime?: number | null
  relative_path?: string | null
  /** 搜索命中歌词正文时的首句高亮片段与时间戳。 */
  lyrics_match?: LyricsMatchSnippet | null
}

/**
 * 将 `TrackTableRow` 转换为播放器 `PlayableTrack`。
 *
 * # 参数
 * - `row`：统一表格曲目行
 *
 * # 返回值
 * - `PlayableTrack`：可播放曲目
 */
export function trackRowToPlayable(row: TrackTableRow): PlayableTrack {
  return {
    id: row.id,
    title: row.title,
    artist: row.artist || '未知艺人',
    durationSeconds: row.duration_seconds ?? null,
    lyricsSourceKind: row.lyrics_source_kind ?? 'none',
    isFavorite: Boolean(row.is_favorite),
    rating: row.rating ?? 0,
  }
}

interface TrackGroupBarProps {
  /** 当前分组模式。 */
  groupMode: TrackGroupMode
  /** 切换分组模式回调。 */
  onChangeGroupMode: (mode: TrackGroupMode) => void
  /** 可选：限制允许展示的模式列表（如单艺人详情页仅展示平铺与按专辑）。 */
  allowedModes?: readonly TrackGroupMode[]
  /** 当前分组总数（仅分组模式下生效）。 */
  groupCount?: number
  /** 是否全部已折叠。 */
  allCollapsed?: boolean
  /** 一键全部折叠/全部展开回调。 */
  onToggleCollapseAll?: () => void
  /** 是否使用紧凑高度。 */
  compact?: boolean
}

const GROUP_MODE_OPTIONS: readonly {
  id: TrackGroupMode
  label: string
  icon: typeof List
}[] = [
  { id: 'flat', label: '平铺', icon: List },
  { id: 'album', label: '按专辑', icon: Disc3 },
  { id: 'artist', label: '按艺人', icon: UserRound },
]

/**
 * 曲目分组维度切换条（平铺 / 按专辑 / 按艺人）+ 分组模式下一键「全部折叠 / 全部展开」。
 *
 * # 参数
 * - `props`：`TrackGroupBarProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TrackGroupBar({
  groupMode,
  onChangeGroupMode,
  allowedModes = ['flat', 'album', 'artist'],
  groupCount = 0,
  allCollapsed = false,
  onToggleCollapseAll,
  compact = false,
}: TrackGroupBarProps) {
  const indicatorId = useId()
  const heightClass = compact ? 'h-7' : 'h-8'
  const btnHeightClass = compact ? 'h-6' : 'h-7'
  const options = GROUP_MODE_OPTIONS.filter((opt) =>
    allowedModes.includes(opt.id),
  )

  return (
    <div className="inline-flex items-center gap-1.5">
      <fieldset
        aria-label="曲目分组方式"
        className={`inline-flex ${heightClass} items-center rounded-md border p-0.5`}
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {options.map((opt) => {
          const Icon = opt.icon
          const active = groupMode === opt.id
          return (
            <button
              key={opt.id}
              type="button"
              aria-pressed={active}
              onClick={() => onChangeGroupMode(opt.id)}
              className={`relative inline-flex ${btnHeightClass} items-center gap-1 rounded px-2 text-[11.5px] font-medium transition-colors`}
              style={{
                color: active
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              {active && (
                <MotionTabIndicator
                  layoutId={`track-group-${indicatorId}`}
                  className="rounded"
                  style={{ background: 'var(--accent-soft)' }}
                />
              )}
              <Icon className="relative z-10 h-3 w-3 shrink-0" />
              <span className="relative z-10">{opt.label}</span>
            </button>
          )
        })}
      </fieldset>

      {groupMode !== 'flat' && groupCount > 0 && onToggleCollapseAll && (
        <button
          type="button"
          onClick={onToggleCollapseAll}
          title={allCollapsed ? '展开全部分组' : '折叠全部分组'}
          aria-label={allCollapsed ? '全部展开' : '全部折叠'}
          className={`melo-pressable inline-flex ${heightClass} items-center gap-1 rounded-md border px-2 text-[11.5px] hover:bg-[var(--bg-hover)]`}
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          {allCollapsed ? (
            <>
              <ChevronsUpDown className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">全部展开</span>
            </>
          ) : (
            <>
              <ChevronsDownUp className="h-3.5 w-3.5" />
              <span className="hidden sm:inline">全部折叠</span>
            </>
          )}
        </button>
      )}
    </div>
  )
}

interface TrackSortBarProps {
  sortBy: TrackSortBy
  sortOrder: SortOrder
  onChangeSort: (sortBy: TrackSortBy) => void
  onToggleOrder: () => void
  compact?: boolean
}

/**
 * 轻量多维度排序选择器（字段下拉 + 升降序一键翻转），与表格列头排序双向联动。
 *
 * # 参数
 * - `sortBy`：当前排序维度
 * - `sortOrder`：当前排序方向
 * - `onChangeSort`：切换排序维度回调
 * - `onToggleOrder`：翻转升降序回调
 * - `compact`：是否使用紧凑高度
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TrackSortBar({
  sortBy,
  sortOrder,
  onChangeSort,
  onToggleOrder,
  compact = false,
}: TrackSortBarProps) {
  const heightClass = compact ? 'h-7' : 'h-8'
  return (
    <div className="inline-flex items-center gap-1">
      <select
        aria-label="选择排序方式"
        value={sortBy}
        onChange={(e) => onChangeSort(e.target.value as TrackSortBy)}
        className={`${heightClass} cursor-pointer rounded-md border px-2 text-xs outline-none transition hover:border-[var(--border-strong)]`}
        style={{
          background:
            sortBy !== 'default' ? 'var(--accent-soft)' : 'var(--bg-surface)',
          borderColor:
            sortBy !== 'default'
              ? 'var(--accent-primary)'
              : 'var(--border-subtle)',
          color:
            sortBy !== 'default'
              ? 'var(--accent-primary)'
              : 'var(--text-secondary)',
        }}
      >
        {TRACK_SORT_OPTIONS.map((opt) => (
          <option key={opt.value} value={opt.value}>
            排序：{opt.label}
          </option>
        ))}
      </select>
      <button
        type="button"
        onClick={onToggleOrder}
        title={
          sortOrder === 'desc'
            ? '当前降序，点击切换为升序'
            : '当前升序，点击切换为降序'
        }
        aria-label={sortOrder === 'desc' ? '切换为升序' : '切换为降序'}
        className={`melo-pressable inline-flex ${heightClass} w-8 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]`}
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-secondary)',
        }}
      >
        {sortOrder === 'desc' ? (
          <ArrowDown className="h-3.5 w-3.5" />
        ) : (
          <ArrowUp className="h-3.5 w-3.5" />
        )}
      </button>
    </div>
  )
}

interface SortHeaderButtonProps {
  label: string
  column: TrackSortBy
  activeSortBy: TrackSortBy
  sortOrder: SortOrder
  onToggle: (column: TrackSortBy) => void
  align?: 'left' | 'right'
}

function SortHeaderButton({
  label,
  column,
  activeSortBy,
  sortOrder,
  onToggle,
  align = 'left',
}: SortHeaderButtonProps) {
  const isActive = activeSortBy === column
  return (
    <button
      type="button"
      onClick={() => onToggle(column)}
      className={`inline-flex items-center gap-1 text-[11px] font-medium transition hover:text-[var(--text-primary)] ${
        align === 'right' ? 'ml-auto justify-end' : 'justify-start'
      }`}
      style={{
        color: isActive ? 'var(--accent-primary)' : 'var(--text-muted)',
      }}
      title={`按「${label}」排序`}
    >
      <span>{label}</span>
      {isActive ? (
        sortOrder === 'desc' ? (
          <ArrowDown className="h-3 w-3 shrink-0" />
        ) : (
          <ArrowUp className="h-3 w-3 shrink-0" />
        )
      ) : (
        <ArrowUpDown className="h-2.5 w-2.5 shrink-0 opacity-45" />
      )}
    </button>
  )
}

const EMPTY_COLLAPSED_SET: ReadonlySet<string> = new Set()

interface TrackTableProps {
  /** 要展示的曲目列表。 */
  songs: TrackTableRow[]
  /** 当前排序维度。 */
  sortBy: TrackSortBy
  /** 当前排序方向。 */
  sortOrder: SortOrder
  /** 点击表头列切换排序回调。 */
  onToggleColumnSort: (column: TrackSortBy) => void
  /** 点击某行或序号起播回调（平铺模式下使用原始索引）。 */
  onPlayRow: (index: number) => void
  /** 可选：点击命中歌词句段时按指定时间偏移（秒）起播回调。 */
  onPlayRowAtOffset?: (index: number, offsetSeconds: number) => void
  /** 可选：分组维度（默认 `'flat'` 平铺）。 */
  groupMode?: TrackGroupMode
  /** 可选：已折叠的分组键集合。 */
  collapsedGroups?: ReadonlySet<string>
  /** 可选：切换单个分组折叠状态回调。 */
  onToggleGroupCollapse?: (groupKey: string) => void
  /** 可选：点击分组头「播放此分组」回调（只播该分组曲目）。 */
  onPlayGroup?: (songs: TrackTableRow[], groupLabel: string) => void
  /** 可选：分组模式下点击组内单曲回调（按分组展示顺序装入整个列表队列并从所点曲目起播）。 */
  onPlayGroupedTrack?: (
    orderedSongs: TrackTableRow[],
    orderedIndex: number,
  ) => void
  /** 可选：打开「编辑歌曲信息」抽屉回调。 */
  onEditTags?: (target: TagEditTarget) => void
  /** 可选：打开单曲听歌足迹抽屉回调。 */
  onInspectSong?: (target: SongFootprintTarget) => void
  /** 轻提示回调。 */
  onNotify: (msg: string) => void
  /** 是否在副标题展示相对路径（适用于文件夹视图）。 */
  showRelativePath?: boolean
  /** 布局密度：`full` 用于主列表，`compact` 用于歌单右侧详情侧栏。 */
  variant?: 'full' | 'compact'
  /** 加载中状态。 */
  isLoading?: boolean
  /** 加载文案。 */
  loadingText?: string
  /** 错误文案（存在时展示错误态）。 */
  errorText?: string | null
  /** 空列表文案。 */
  emptyText?: string
  /** 可选：触底预加载下一页回调（无限滚动用）。 */
  onNearEnd?: () => void
  /** 可选：底部追加状态条（如「正在加载更多曲目…」）。 */
  footerHint?: string | null
  /** 可选：当表格嵌入外层滚动容器时设定固定最大高度，否则占满父 flex 容器。 */
  className?: string
}

/**
 * 统一虚拟滚动曲目表格组件（支持平铺 / 按专辑分组 / 按艺人分组、粘性可点击排序表头、折叠分组头、红心喜欢与半星评分）：
 * 统一复用于「全部歌曲」「我喜欢的音乐」「文件夹」「歌单详情」「专辑/艺人详情」，保证数千首曲目 60fps 流畅滚动。
 *
 * # 参数
 * - `props`：`TrackTableProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TrackTable({
  songs,
  sortBy,
  sortOrder,
  onToggleColumnSort,
  onPlayRow,
  onPlayRowAtOffset,
  groupMode = 'flat',
  collapsedGroups = EMPTY_COLLAPSED_SET,
  onToggleGroupCollapse,
  onPlayGroup,
  onPlayGroupedTrack,
  onEditTags,
  onInspectSong,
  onNotify,
  showRelativePath = false,
  variant = 'full',
  isLoading = false,
  loadingText = '正在加载曲目…',
  errorText = null,
  emptyText = '暂无曲目',
  onNearEnd,
  footerHint = null,
  className = 'relative flex-1 overflow-x-hidden overflow-y-auto',
}: TrackTableProps) {
  const scrollContainerRef = useRef<HTMLDivElement | null>(null)
  const preferenceMutation = useSongPreferenceMutation(onNotify)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const immersiveOpen = usePlayerStore((s) => s.immersiveOpen)
  const insertPlayNext = usePlayerStore((s) => s.insertPlayNext)

  const currentSongId =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]?.id
      : null

  const grouped = useMemo(
    () => buildGroupedTrackRows(songs, groupMode, collapsedGroups),
    [songs, groupMode, collapsedGroups],
  )

  const trackRowHeight = variant === 'compact' ? 46 : 44
  const groupHeaderHeight = 46
  const hasLyricsMatches = useMemo(
    () => songs.some((song) => Boolean(song.lyrics_match)),
    [songs],
  )

  const rowVirtualizer = useVirtualizer({
    count: grouped.virtualItems.length,
    getScrollElement: () => scrollContainerRef.current,
    estimateSize: (index) => {
      const item = grouped.virtualItems[index]
      if (item?.type === 'header') return groupHeaderHeight
      return item?.song.lyrics_match ? trackRowHeight + 20 : trackRowHeight
    },
    getItemKey: (index) => grouped.virtualItems[index]?.key ?? index,
    overscan: 10,
  })

  useEffect(() => {
    if ((groupMode || hasLyricsMatches) && trackRowHeight > 0) {
      rowVirtualizer.measure()
    }
  }, [groupMode, trackRowHeight, hasLyricsMatches, rowVirtualizer])

  const virtualRows = rowVirtualizer.getVirtualItems()
  const lastRow = virtualRows.at(-1)?.index ?? -1

  useEffect(() => {
    if (
      onNearEnd &&
      grouped.virtualItems.length > 0 &&
      lastRow >= grouped.virtualItems.length - 12
    ) {
      onNearEnd()
    }
  }, [onNearEnd, grouped.virtualItems.length, lastRow])

  const timeColumn: TrackSortBy =
    sortBy === 'file_mtime' ? 'file_mtime' : 'added_at'
  const timeColumnLabel = sortBy === 'file_mtime' ? '文件时间' : '加入时间'

  const gridClass =
    variant === 'compact'
      ? 'grid-cols-[minmax(0,1fr)_96px_44px] sm:grid-cols-[minmax(120px,1fr)_116px_74px_46px]'
      : 'grid-cols-[minmax(0,1fr)_32px_62px] sm:grid-cols-[minmax(0,1fr)_136px_48px_84px] md:grid-cols-[36px_minmax(150px,2fr)_136px_52px_88px] xl:grid-cols-[40px_minmax(180px,2fr)_144px_92px_56px_88px]'

  return (
    <div
      ref={scrollContainerRef}
      className={className}
      style={{ background: 'var(--bg-surface)' }}
    >
      {/* 粘性可排序表头 */}
      <div
        className={`sticky top-0 z-10 grid h-8.5 ${gridClass} items-center gap-1 border-b px-3 text-[11px] font-medium backdrop-blur-md sm:px-4`}
        style={{
          background: 'color-mix(in srgb, var(--bg-canvas) 93%, transparent)',
          borderColor: 'var(--border-subtle)',
          color: 'var(--text-muted)',
        }}
      >
        {variant === 'full' && <span className="hidden md:inline">#</span>}
        <div className="flex min-w-0 items-center gap-2">
          <SortHeaderButton
            label="曲目"
            column="title"
            activeSortBy={sortBy}
            sortOrder={sortOrder}
            onToggle={onToggleColumnSort}
          />
          <span className="opacity-35">/</span>
          <SortHeaderButton
            label="艺人"
            column="artist"
            activeSortBy={sortBy}
            sortOrder={sortOrder}
            onToggle={onToggleColumnSort}
          />
        </div>
        <div className="flex items-center">
          <span className={variant === 'full' ? 'sm:hidden' : 'hidden'}>
            喜欢
          </span>
          <span
            className={
              variant === 'full' ? 'hidden sm:inline-flex' : 'inline-flex'
            }
          >
            <SortHeaderButton
              label={variant === 'compact' ? '评分' : '喜欢 / 评分'}
              column="rating"
              activeSortBy={sortBy}
              sortOrder={sortOrder}
              onToggle={onToggleColumnSort}
            />
          </span>
        </div>
        <div
          className={
            variant === 'full'
              ? 'hidden items-center xl:flex'
              : 'hidden items-center sm:flex'
          }
        >
          <SortHeaderButton
            label={timeColumnLabel}
            column={timeColumn}
            activeSortBy={sortBy}
            sortOrder={sortOrder}
            onToggle={onToggleColumnSort}
          />
        </div>
        <div
          className={
            variant === 'full'
              ? 'hidden items-center justify-end sm:flex'
              : 'flex items-center justify-end'
          }
        >
          <SortHeaderButton
            label="时长"
            column="duration"
            activeSortBy={sortBy}
            sortOrder={sortOrder}
            onToggle={onToggleColumnSort}
            align="right"
          />
        </div>
        {variant === 'full' && <span className="text-right">操作</span>}
      </div>

      {isLoading ? (
        <div
          className="py-16 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          {loadingText}
        </div>
      ) : errorText ? (
        <div
          className="py-16 text-center text-xs"
          style={{ color: 'var(--signal-danger, #e5486d)' }}
        >
          {errorText}
        </div>
      ) : songs.length === 0 ? (
        <div
          className="py-16 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          {emptyText}
        </div>
      ) : (
        <div
          className="relative w-full"
          style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
        >
          {virtualRows.map((vRow) => {
            const item = grouped.virtualItems[vRow.index]
            if (!item) return null

            if (item.type === 'header') {
              const { group, collapsed } = item
              const isArtistGroup = group.kind === 'artist'
              return (
                <div
                  key={vRow.key}
                  data-group-header={group.key}
                  className="group absolute right-0 left-0 flex items-center justify-between gap-2 border-b px-3 sm:px-4"
                  style={{
                    height: `${groupHeaderHeight}px`,
                    transform: `translateY(${vRow.start}px)`,
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <button
                    type="button"
                    onClick={() => onToggleGroupCollapse?.(group.key)}
                    aria-expanded={!collapsed}
                    aria-label={`${collapsed ? '展开' : '折叠'}分组 ${group.label}`}
                    className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
                  >
                    <span
                      className="flex h-5 w-5 shrink-0 items-center justify-center rounded transition-colors hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <ChevronRight
                        className={`h-3.5 w-3.5 transition-transform duration-200 ${
                          collapsed ? '' : 'rotate-90'
                        }`}
                      />
                    </span>

                    <div
                      className={`flex h-7 w-7 shrink-0 items-center justify-center overflow-hidden text-[10px] font-semibold text-white ${
                        isArtistGroup ? 'rounded-full' : 'rounded-[5px]'
                      }`}
                      style={{ background: coverFallbackGradient(group.label) }}
                    >
                      <img
                        src={buildSongArtworkUrl(group.coverSongId, 'thumb')}
                        alt=""
                        loading="lazy"
                        decoding="async"
                        onError={(e) => {
                          e.currentTarget.style.display = 'none'
                        }}
                        className="h-full w-full object-cover"
                      />
                    </div>

                    <div className="flex min-w-0 items-baseline gap-2">
                      <span className="truncate text-xs font-semibold">
                        {group.label}
                      </span>
                      <span
                        className="font-mono-num shrink-0 text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {group.count} 首 ·{' '}
                        {formatTotalDuration(group.totalDurationSeconds)}
                      </span>
                    </div>
                  </button>

                  {onPlayGroup && (
                    <button
                      type="button"
                      onClick={() => onPlayGroup(group.songs, group.label)}
                      title={`播放此分组「${group.label}」`}
                      aria-label={`播放分组 ${group.label}`}
                      className="melo-pressable inline-flex h-7 shrink-0 items-center gap-1 rounded-md border px-2 text-[11px] font-medium transition hover:border-[var(--accent-primary)] hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      <Play className="h-3 w-3 fill-current" />
                      <span>播放此分组</span>
                    </button>
                  )}
                </div>
              )
            }

            const { song, originalIndex, orderedIndex, indexInGroup } = item
            const active = song.id === currentSongId
            const isFavorite = Boolean(song.is_favorite)
            const rating = song.rating ?? 0
            const dateInfo = formatTrackDate(
              song.added_at,
              song.file_mtime,
              sortBy,
            )
            const triggerPlay = () => {
              if (groupMode !== 'flat' && onPlayGroupedTrack) {
                onPlayGroupedTrack(grouped.orderedSongs, orderedIndex)
              } else {
                onPlayRow(originalIndex)
              }
            }

            return (
              <div
                key={vRow.key}
                className={`group absolute right-0 left-0 grid ${gridClass} items-center gap-1 border-b px-3 transition-colors hover:bg-[var(--bg-hover)] sm:px-4`}
                style={{
                  height: `${trackRowHeight}px`,
                  transform: `translateY(${vRow.start}px)`,
                  borderColor: 'var(--border-subtle)',
                  background: active ? 'var(--accent-soft)' : undefined,
                }}
              >
                {variant === 'full' && (
                  <button
                    type="button"
                    onClick={triggerPlay}
                    className="font-mono-num hidden h-full items-center text-left text-[11px] md:flex"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-muted)',
                      fontWeight: active ? 600 : 400,
                    }}
                    aria-label={`播放 ${song.title}`}
                  >
                    {active ? (
                      <>
                        <span className="inline-flex group-hover:hidden">
                          <PlayingEqualizer
                            playing={isPlaying && !immersiveOpen}
                          />
                        </span>
                        <span className="hidden group-hover:inline-flex">
                          {isPlaying ? (
                            <Pause className="h-3.5 w-3.5" />
                          ) : (
                            <Play className="h-3.5 w-3.5" />
                          )}
                        </span>
                      </>
                    ) : (
                      <>
                        <span className="group-hover:hidden">
                          {indexInGroup}
                        </span>
                        <Play className="hidden h-3 w-3 fill-current group-hover:inline-flex" />
                      </>
                    )}
                  </button>
                )}

                <div className="flex min-w-0 items-center gap-2.5 pr-2 text-left">
                  {variant === 'full' && (
                    <button
                      type="button"
                      onClick={triggerPlay}
                      aria-label={`播放 ${song.title}`}
                      className="flex h-7.5 w-7.5 shrink-0 items-center justify-center overflow-hidden rounded-[5px] text-[10px] font-semibold text-white"
                      style={{ background: coverFallbackGradient(song.title) }}
                    >
                      <img
                        src={buildSongArtworkUrl(song.id, 'thumb')}
                        alt=""
                        loading="lazy"
                        decoding="async"
                        onError={(e) => {
                          e.currentTarget.style.display = 'none'
                        }}
                        className="h-full w-full object-cover"
                      />
                    </button>
                  )}
                  <div className="min-w-0 flex-1">
                    <button
                      type="button"
                      onClick={triggerPlay}
                      className="block w-full min-w-0 text-left"
                    >
                      <div
                        className="truncate text-[13px] font-medium"
                        style={{
                          color: active
                            ? 'var(--accent-primary)'
                            : 'var(--text-primary)',
                        }}
                      >
                        {song.title}
                      </div>
                      <div
                        className="flex items-center gap-1.5 truncate text-[11px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        <span className="truncate">
                          {song.artist || '未知艺人'}
                        </span>
                        {groupMode !== 'album' && song.album && (
                          <>
                            <span className="opacity-40">·</span>
                            <span
                              className="truncate text-[10.5px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {song.album}
                            </span>
                          </>
                        )}
                        {showRelativePath && song.relative_path && (
                          <>
                            <span className="opacity-40">·</span>
                            <span
                              className="truncate text-[10.5px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {song.relative_path}
                            </span>
                          </>
                        )}
                      </div>
                    </button>
                    {song.lyrics_match && (
                      <div className="mt-0.5 flex items-center gap-1.5 truncate text-[11px]">
                        <button
                          type="button"
                          onClick={() => {
                            if (onPlayRowAtOffset) {
                              onPlayRowAtOffset(
                                originalIndex,
                                song.lyrics_match?.timestamp_seconds ?? 0,
                              )
                            } else {
                              triggerPlay()
                            }
                          }}
                          title={
                            song.lyrics_match.timestamp_seconds != null
                              ? `点击从 ${formatDuration(song.lyrics_match.timestamp_seconds)} 播放此句歌词`
                              : '点击播放此曲'
                          }
                          className="inline-flex max-w-full items-center gap-1 truncate rounded px-1.5 py-0.5 transition hover:opacity-90"
                          style={{
                            background: 'var(--accent-soft)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          {song.lyrics_match.timestamp_seconds != null && (
                            <span
                              className="shrink-0 font-mono text-[10px] font-semibold"
                              style={{ color: 'var(--accent-primary)' }}
                            >
                              {formatDuration(
                                song.lyrics_match.timestamp_seconds,
                              )}
                            </span>
                          )}
                          <span className="truncate">
                            ♪{' '}
                            {splitHighlightedSnippet(
                              song.lyrics_match.line_text,
                              song.lyrics_match.matched_term,
                            ).map((seg) =>
                              seg.highlight ? (
                                <mark
                                  key={seg.offset}
                                  className="rounded-xs px-0.5 font-semibold"
                                  style={{
                                    background: 'var(--accent-primary)',
                                    color: '#ffffff',
                                  }}
                                >
                                  {seg.text}
                                </mark>
                              ) : (
                                <span key={seg.offset}>{seg.text}</span>
                              ),
                            )}
                          </span>
                        </button>
                      </div>
                    )}
                  </div>
                </div>

                <div className="flex items-center gap-1">
                  <FavoriteButton
                    isFavorite={isFavorite}
                    label={song.title}
                    onToggle={() =>
                      preferenceMutation.mutate({
                        songId: song.id,
                        isFavorite: !isFavorite,
                      })
                    }
                  />
                  <span
                    className={
                      variant === 'full'
                        ? 'hidden sm:inline-flex'
                        : 'inline-flex'
                    }
                  >
                    <HalfStarRating
                      value={rating}
                      ariaLabel={`${song.title} 评分`}
                      onChange={(nextRating) =>
                        preferenceMutation.mutate({
                          songId: song.id,
                          rating: nextRating,
                        })
                      }
                    />
                  </span>
                </div>

                <span
                  className={`font-mono-num truncate text-[11px] ${
                    variant === 'full' ? 'hidden xl:inline' : 'hidden sm:inline'
                  }`}
                  style={{ color: 'var(--text-muted)' }}
                  title={dateInfo.full}
                >
                  {dateInfo.short}
                </span>

                <span
                  className={`font-mono-num text-right text-[11.5px] ${
                    variant === 'full' ? 'hidden sm:inline' : ''
                  }`}
                  style={{ color: 'var(--text-secondary)' }}
                >
                  {formatDuration(song.duration_seconds)}
                </span>

                {variant === 'full' && (
                  <div
                    className={`flex items-center justify-end gap-1 transition sm:group-hover:opacity-100 ${
                      active ? 'opacity-90' : 'opacity-75 sm:opacity-25'
                    }`}
                  >
                    <button
                      type="button"
                      onClick={() => {
                        insertPlayNext(trackRowToPlayable(song))
                        onNotify(`已设为下一首播放：${song.title}`)
                      }}
                      className="hidden h-6 w-6 items-center justify-center rounded border hover:border-[var(--border-strong)] sm:inline-flex"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                      title="下一首播放"
                      aria-label={`下一首播放 ${song.title}`}
                    >
                      <ListPlus className="h-3 w-3" />
                    </button>
                    {onInspectSong && (
                      <button
                        type="button"
                        onClick={() =>
                          onInspectSong({
                            id: song.id,
                            title: song.title,
                            artist: song.artist ?? '',
                          })
                        }
                        className="inline-flex h-6 w-6 items-center justify-center rounded border hover:border-[var(--border-strong)]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                        title="查看听歌足迹与播放记录"
                        aria-label={`查看 ${song.title} 听歌足迹`}
                      >
                        <BarChart3 className="h-3 w-3" />
                      </button>
                    )}
                    {onEditTags && (
                      <button
                        type="button"
                        onClick={() =>
                          onEditTags({
                            id: song.id,
                            title: song.title,
                            artist: song.artist ?? '',
                            album: song.album ?? null,
                          })
                        }
                        className="inline-flex h-6 w-6 items-center justify-center rounded border hover:border-[var(--border-strong)]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                        title="编辑歌曲信息"
                        aria-label={`编辑 ${song.title} 歌曲信息`}
                      >
                        <Tag className="h-3 w-3" />
                      </button>
                    )}
                  </div>
                )}
              </div>
            )
          })}
        </div>
      )}

      {footerHint && (
        <div
          className="py-3 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          {footerHint}
        </div>
      )}
    </div>
  )
}
