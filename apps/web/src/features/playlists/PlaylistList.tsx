import type { PlaylistKind, PlaylistSummary } from '@/api/playlist'
import { EmptyState } from '@/components/EmptyState'

import styles from './playlists.module.css'

export type PlaylistListProps = {
  /** 歌单列表。 */
  items: PlaylistSummary[]
  /** 点击详情。 */
  onOpen: (name: string) => void
  /** 删除（仅 static 展示）。 */
  onDelete?: (playlist: PlaylistSummary) => void
  /** 载入并播放。 */
  onPlay?: (playlist: PlaylistSummary) => void
}

/**
 * 将 kind 映射为 chip 样式类。
 *
 * @param kind 歌单类型
 * @returns CSS module 类名
 */
export function kindChipClass(kind: PlaylistKind): string {
  const base = styles.chip ?? 'chip'
  if (kind === 'smart') {
    return `${base} ${styles.chipSmart ?? ''}`.trim()
  }
  if (kind === 'ephemeral') {
    return `${base} ${styles.chipEphemeral ?? ''}`.trim()
  }
  if (kind === 'static') {
    return `${base} ${styles.chipStatic ?? ''}`.trim()
  }
  return base
}

/**
 * 歌单类型展示文案（颜色 + 文字，不单靠色差）。
 *
 * @param kind 歌单类型
 * @returns 文案
 */
export function kindLabel(kind: PlaylistKind): string {
  if (kind === 'smart') {
    return 'smart'
  }
  if (kind === 'ephemeral') {
    return 'ephemeral'
  }
  if (kind === 'static') {
    return 'static'
  }
  return String(kind)
}

/**
 * 歌单列表：名称 + kind chip + 数量。
 *
 * @param props 组件属性
 * @returns 列表节点
 */
export function PlaylistList({
  items,
  onOpen,
  onDelete,
  onPlay,
}: PlaylistListProps) {
  if (items.length === 0) {
    return (
      <EmptyState
        title="还没有歌单"
        description="创建一个静态歌单，或从 CLI 同步已有歌单。"
        hint="melo playlist create Favorites"
      />
    )
  }

  return (
    <ul className={styles.list} data-testid="playlist-list">
      {items.map((playlist) => {
        const isStatic = playlist.kind === 'static'
        return (
          <li
            key={`${playlist.kind}:${playlist.name}`}
            className={styles.listItem}
          >
            <button
              type="button"
              className={styles.itemMain}
              data-testid={`playlist-row-${playlist.name}`}
              onClick={() => {
                onOpen(playlist.name)
              }}
            >
              <p className={styles.itemName}>{playlist.name}</p>
              <div className={styles.itemMeta}>
                <span className={kindChipClass(playlist.kind)}>
                  {kindLabel(playlist.kind)}
                </span>
                <span>{playlist.count} 首</span>
              </div>
            </button>
            <div className={styles.itemActions}>
              {onPlay ? (
                <button
                  type="button"
                  className={styles.secondaryBtn}
                  data-testid={`playlist-play-${playlist.name}`}
                  onClick={() => {
                    onPlay(playlist)
                  }}
                >
                  播放
                </button>
              ) : null}
              {isStatic && onDelete ? (
                <button
                  type="button"
                  className={styles.dangerBtn}
                  data-testid={`playlist-delete-${playlist.name}`}
                  onClick={() => {
                    onDelete(playlist)
                  }}
                >
                  删除
                </button>
              ) : null}
            </div>
          </li>
        )
      })}
    </ul>
  )
}
