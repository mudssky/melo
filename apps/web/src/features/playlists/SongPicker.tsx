import { useEffect, useId, useMemo, useState } from 'react'

import { type LibrarySongSummary, useSongs } from '@/api/library'
import { EmptyLibraryState } from '@/components/EmptyState'
import { TrackRowSkeleton } from '@/components/TrackRow'

import styles from './playlists.module.css'

export type SongPickerProps = {
  /** 是否打开。 */
  open: boolean
  /** 提交进行中。 */
  pending?: boolean
  /** 错误信息。 */
  errorMessage?: string | null
  /** 已在歌单中的歌曲 ID（禁选或默认勾选外的提示）。 */
  existingSongIds?: number[]
  /** 关闭。 */
  onClose: () => void
  /** 确认选中的歌曲。 */
  onConfirm: (songIds: number[]) => void
}

/**
 * 从媒体库多选歌曲加入歌单。
 *
 * @param props 组件属性
 * @returns 选择器节点；关闭时返回 null
 */
export function SongPicker({
  open,
  pending = false,
  errorMessage = null,
  existingSongIds = [],
  onClose,
  onConfirm,
}: SongPickerProps) {
  const titleId = useId()
  const songsQuery = useSongs()
  const [selected, setSelected] = useState<Set<number>>(new Set())
  const existing = useMemo(() => new Set(existingSongIds), [existingSongIds])

  useEffect(() => {
    if (!open) {
      return
    }
    setSelected(new Set())
  }, [open])

  useEffect(() => {
    if (!open) {
      return
    }

    /**
     * Esc 关闭。
     *
     * @param event 键盘事件
     * @returns 无
     */
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') {
        event.preventDefault()
        onClose()
      }
    }

    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
    }
  }, [open, onClose])

  if (!open) {
    return null
  }

  const items: LibrarySongSummary[] =
    songsQuery.data?.pages.flatMap((page) => page.items) ?? []

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="关闭选歌面板"
        data-testid="song-picker-backdrop"
        onClick={onClose}
      />
      <div className={styles.dialogLayer}>
        <div
          className={`${styles.dialog} ${styles.dialogWide}`}
          role="dialog"
          aria-modal="true"
          aria-labelledby={titleId}
          data-testid="song-picker"
        >
          <h2 id={titleId} className={styles.dialogTitle}>
            从媒体库添加歌曲
          </h2>
          <div className={styles.pickerBody}>
            {songsQuery.isLoading ? <TrackRowSkeleton count={6} /> : null}
            {songsQuery.isError ? (
              <div
                className={`${styles.banner} ${styles.bannerError}`}
                role="alert"
              >
                <span>
                  {songsQuery.error instanceof Error
                    ? songsQuery.error.message
                    : '加载歌曲失败'}
                </span>
                <button
                  type="button"
                  className={styles.secondaryBtn}
                  onClick={() => {
                    void songsQuery.refetch()
                  }}
                >
                  重试
                </button>
              </div>
            ) : null}
            {!songsQuery.isLoading &&
            !songsQuery.isError &&
            items.length === 0 ? (
              <EmptyLibraryState
                onRetry={() => {
                  void songsQuery.refetch()
                }}
              />
            ) : null}
            {!songsQuery.isLoading &&
            !songsQuery.isError &&
            items.length > 0 ? (
              <ul className={styles.pickerList} aria-label="可选歌曲">
                {items.map((song) => {
                  const checked = selected.has(song.id)
                  const alreadyIn = existing.has(song.id)
                  return (
                    <li key={song.id}>
                      <label
                        className={`${styles.pickerItem} ${checked ? styles.pickerItemSelected : ''}`}
                      >
                        <input
                          type="checkbox"
                          checked={checked}
                          disabled={pending}
                          data-testid={`song-picker-item-${song.id}`}
                          onChange={() => {
                            setSelected((prev) => {
                              const next = new Set(prev)
                              if (next.has(song.id)) {
                                next.delete(song.id)
                              } else {
                                next.add(song.id)
                              }
                              return next
                            })
                          }}
                        />
                        <span>
                          {song.title}
                          {alreadyIn ? (
                            <span className={styles.subtitle}> · 已在歌单</span>
                          ) : null}
                        </span>
                      </label>
                    </li>
                  )
                })}
              </ul>
            ) : null}
            {songsQuery.hasNextPage ? (
              <button
                type="button"
                className={styles.secondaryBtn}
                disabled={songsQuery.isFetchingNextPage || pending}
                onClick={() => {
                  void songsQuery.fetchNextPage()
                }}
              >
                {songsQuery.isFetchingNextPage ? '加载中…' : '加载更多'}
              </button>
            ) : null}
            {errorMessage ? (
              <p className={styles.bannerError} role="alert">
                {errorMessage}
              </p>
            ) : null}
          </div>
          <div className={styles.dialogActions}>
            <button
              type="button"
              className={styles.secondaryBtn}
              disabled={pending}
              onClick={onClose}
            >
              取消
            </button>
            <button
              type="button"
              className={styles.primaryBtn}
              disabled={pending || selected.size === 0}
              data-testid="song-picker-confirm"
              onClick={() => {
                onConfirm([...selected])
              }}
            >
              {pending ? '添加中…' : `添加 ${selected.size} 首`}
            </button>
          </div>
        </div>
      </div>
    </>
  )
}
