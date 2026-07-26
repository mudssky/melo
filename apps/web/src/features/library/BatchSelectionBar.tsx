import type { PlaylistSummary } from '@/api/playlist'

import styles from './library.module.css'

export type BatchSelectionBarProps = {
  /** 已选数量。 */
  selectedCount: number
  /** 当前页是否可全选。 */
  pageCount: number
  /** 是否有进行中的批量操作。 */
  pending?: boolean
  /** 静态歌单列表（已过滤）。 */
  staticPlaylists: PlaylistSummary[]
  /** 当前选中的目标歌单名。 */
  targetPlaylist: string
  /** 歌单选择变化。 */
  onTargetPlaylistChange: (name: string) => void
  /** 全选当前页。 */
  onSelectAllPage: () => void
  /** 清除选择。 */
  onClear: () => void
  /** 批量入队。 */
  onAddToQueue: () => void
  /** 批量入歌单。 */
  onAddToPlaylist: () => void
}

/**
 * 库多选工具条：全选/清除/入队/入静态歌单。
 *
 * @param props 属性
 * @returns 工具条节点
 */
export function BatchSelectionBar({
  selectedCount,
  pageCount,
  pending = false,
  staticPlaylists,
  targetPlaylist,
  onTargetPlaylistChange,
  onSelectAllPage,
  onClear,
  onAddToQueue,
  onAddToPlaylist,
}: BatchSelectionBarProps) {
  const empty = selectedCount === 0
  const noStatic = staticPlaylists.length === 0

  return (
    <div
      className={styles.batchBar}
      data-testid="batch-selection-bar"
      role="toolbar"
      aria-label="批量操作"
    >
      <span
        className={styles.batchCount}
        aria-live="polite"
        data-testid="batch-selected-count"
      >
        已选 {selectedCount} 首
      </span>
      <div className={styles.batchActions}>
        <button
          type="button"
          className={styles.batchBtn}
          disabled={pending || pageCount === 0}
          onClick={onSelectAllPage}
          data-testid="batch-select-all"
        >
          全选当前页
        </button>
        <button
          type="button"
          className={styles.batchBtn}
          disabled={pending || empty}
          onClick={onClear}
          data-testid="batch-clear"
        >
          清除选择
        </button>
        <button
          type="button"
          className={styles.batchBtnPrimary}
          disabled={pending || empty}
          onClick={onAddToQueue}
          data-testid="batch-add-queue"
        >
          加入队列
        </button>
        <label className={styles.batchPlaylistField}>
          <span className={styles.srOnly}>目标静态歌单</span>
          <select
            className={styles.batchSelect}
            value={targetPlaylist}
            disabled={pending || noStatic}
            onChange={(event) => {
              onTargetPlaylistChange(event.target.value)
            }}
            data-testid="batch-playlist-select"
            aria-label="目标静态歌单"
          >
            <option value="">
              {noStatic ? '无静态歌单' : '选择静态歌单…'}
            </option>
            {staticPlaylists.map((playlist) => (
              <option key={playlist.name} value={playlist.name}>
                {playlist.name}
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className={styles.batchBtnPrimary}
          disabled={pending || empty || !targetPlaylist}
          onClick={onAddToPlaylist}
          data-testid="batch-add-playlist"
          title={
            noStatic ? '请先创建静态歌单；smart 歌单请用规则 sync' : undefined
          }
        >
          加入歌单
        </button>
      </div>
    </div>
  )
}
