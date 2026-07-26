import { Info, ListPlus, Music2 } from 'lucide-react'

import styles from './TrackRow.module.css'

/** TrackRow 可展示的曲目字段（列表摘要可能缺 artist/duration）。 */
export type TrackRowData = {
  /** 歌曲 ID。 */
  id: number
  /** 标题。 */
  title: string
  /** 艺术家（可选）。 */
  artist?: string | null | undefined
  /** 时长秒数（可选）。 */
  durationSeconds?: number | null | undefined
  /** 封面 URL（可选）。 */
  coverUrl?: string | null | undefined
}

export type TrackRowProps = {
  /** 曲目数据。 */
  track: TrackRowData
  /** 是否高亮（当前曲等）。 */
  active?: boolean
  /** 加入队列或点播进行中。 */
  queuePending?: boolean
  /** 是否处于多选选中态。 */
  selected?: boolean
  /** 是否展示多选 checkbox。 */
  selectable?: boolean
  /** 切换多选；与主播放分离。 */
  onToggleSelect?: (track: TrackRowData) => void
  /** 主区域点击：立即播放（Insert-as-current）。 */
  onPlay?: (track: TrackRowData) => void
  /** 「+」按钮：仅加入队列。 */
  onAddToQueue?: (track: TrackRowData) => void
  /** 打开详情。 */
  onOpenDetail?: (track: TrackRowData) => void
}

/**
 * 将秒数格式化为 `m:ss`。
 *
 * @param seconds 秒数；缺失时返回 `—`
 * @returns 时长文本
 */
export function formatDuration(seconds?: number | null): string {
  if (seconds == null || Number.isNaN(seconds) || seconds < 0) {
    return '—'
  }
  const total = Math.floor(seconds)
  const mins = Math.floor(total / 60)
  const secs = total % 60
  return `${mins}:${secs.toString().padStart(2, '0')}`
}

/**
 * 曲目行：封面 | 标题/艺术家 | 时长 | 操作。
 *
 * 主区域是真实 button（加入队列）；详情为独立 button，避免嵌套交互元素。
 *
 * @param props 组件属性
 * @returns 行节点
 */
export function TrackRow({
  track,
  active = false,
  queuePending = false,
  selected = false,
  selectable = false,
  onToggleSelect,
  onPlay,
  onAddToQueue,
  onOpenDetail,
}: TrackRowProps) {
  return (
    <div
      className={active ? `${styles.row} ${styles.rowActive}` : styles.row}
      data-testid="track-row"
      data-song-id={track.id}
      data-selected={selected ? 'true' : 'false'}
    >
      {selectable ? (
        <label className={styles.selectHit} data-testid="track-select-label">
          <input
            type="checkbox"
            className={styles.checkbox}
            checked={selected}
            onChange={() => {
              onToggleSelect?.(track)
            }}
            onClick={(event) => {
              // 避免冒泡到父级列表手势
              event.stopPropagation()
            }}
            aria-label={`选择 ${track.title}`}
            data-testid="track-select"
          />
        </label>
      ) : null}
      <button
        type="button"
        className={styles.main}
        onClick={() => onPlay?.(track)}
        disabled={queuePending}
        aria-label={`播放 ${track.title}${track.artist ? ` · ${track.artist}` : ''}`}
        data-testid="track-main"
      >
        <div className={styles.cover} aria-hidden>
          {track.coverUrl ? (
            <img src={track.coverUrl} alt="" loading="lazy" decoding="async" />
          ) : (
            <Music2 size={18} />
          )}
        </div>
        <div className={styles.meta}>
          <p className={styles.title} title={track.title}>
            {track.title}
          </p>
          <p className={styles.artist} title={track.artist ?? undefined}>
            {track.artist || '未知艺术家'}
          </p>
        </div>
        <span className={styles.duration}>
          {formatDuration(track.durationSeconds)}
        </span>
      </button>
      <div className={styles.actions}>
        <button
          type="button"
          className={`${styles.iconBtn} ${styles.iconBtnPrimary}`}
          aria-label={`将 ${track.title} 加入队列`}
          disabled={queuePending}
          onClick={(event) => {
            event.stopPropagation()
            onAddToQueue?.(track)
          }}
          data-testid="track-add-queue"
        >
          <ListPlus size={18} aria-hidden />
        </button>
        <button
          type="button"
          className={styles.iconBtn}
          aria-label={`查看 ${track.title} 详情`}
          onClick={(event) => {
            event.stopPropagation()
            onOpenDetail?.(track)
          }}
          data-testid="track-open-detail"
        >
          <Info size={18} aria-hidden />
        </button>
      </div>
    </div>
  )
}

/**
 * 列表骨架行（loading >300ms 时使用）。
 *
 * @param count 行数
 * @returns 骨架节点
 */
export function TrackRowSkeleton({ count = 8 }: { count?: number }) {
  const keys = Array.from(
    { length: count },
    (_, index) => `skeleton-row-${index + 1}`,
  )
  return (
    <div data-testid="track-row-skeleton" aria-hidden>
      {keys.map((key) => (
        <div className={styles.skeleton} key={key}>
          <div className={`${styles.pulse} ${styles.pulseCover}`} />
          <div>
            <div className={`${styles.pulse} ${styles.pulseTitle}`} />
            <div className={`${styles.pulse} ${styles.pulseSub}`} />
          </div>
          <div className={`${styles.pulse} ${styles.pulseDuration}`} />
        </div>
      ))}
    </div>
  )
}
