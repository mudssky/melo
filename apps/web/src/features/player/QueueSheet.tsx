import { ChevronDown, ChevronUp, Play, Trash2, X } from 'lucide-react'
import { useCallback, useState } from 'react'

import {
  clearQueue,
  moveQueueItem,
  nextQueueIndex,
  playQueueIndex,
  previousQueueIndex,
  removeQueueItem,
} from '@/api/queue'
import type { PlayerSnapshot } from '@/api/types'
import { runPlayerCommand } from '@/features/player/usePlaybackSync'

import styles from './PlayerBar.module.css'

type QueueSheetProps = {
  /** 是否展开 */
  open: boolean
  /** 队列标题预览（按播放顺序） */
  items: string[]
  /** 当前曲索引 */
  currentIndex: number | null
  /** 关闭回调 */
  onClose: () => void
}

/**
 * 队列展开面板：当前曲高亮、播放索引、上移/下移、删除、清空确认。
 *
 * @param props 组件属性
 * @returns QueueSheet 节点
 */
export function QueueSheet({
  open,
  items,
  currentIndex,
  onClose,
}: QueueSheetProps) {
  const [confirmClear, setConfirmClear] = useState(false)
  const [pending, setPending] = useState(false)
  const [errorMessage, setErrorMessage] = useState<string | null>(null)

  /**
   * 执行队列变更命令并写入播放 store。
   *
   * @param command 返回 PlayerSnapshot 的异步命令
   * @returns 无
   */
  const runQueueCommand = useCallback(
    async (command: () => Promise<PlayerSnapshot>) => {
      setPending(true)
      setErrorMessage(null)
      try {
        const snapshot = await runPlayerCommand(command)
        if (!snapshot) {
          setErrorMessage('队列操作失败')
        }
      } finally {
        setPending(false)
      }
    },
    [],
  )

  if (!open) {
    return null
  }

  // 预览列表无稳定 id，用「序号+标题」生成渲染 key
  const rows = items.map((title, index) => ({
    title,
    index,
    key: `queue:${index}:${title}`,
  }))

  return (
    <div
      className={styles.queueSheet}
      role="dialog"
      aria-label="播放队列"
      data-testid="queue-sheet"
    >
      <div className={styles.queueHeader}>
        <span>播放队列 · {items.length}</span>
        <div className={styles.queueHeaderActions}>
          <button
            type="button"
            className={styles.queueDangerButton}
            aria-label="清空队列"
            disabled={pending || items.length === 0}
            data-testid="queue-clear"
            onClick={() => {
              setConfirmClear(true)
            }}
          >
            清空
          </button>
          <button
            type="button"
            className={styles.iconButton}
            aria-label="关闭队列"
            onClick={onClose}
          >
            <X size={16} aria-hidden />
            <span className={styles.srOnly}>关闭</span>
          </button>
        </div>
      </div>

      {errorMessage ? (
        <p className={styles.queueError} role="alert">
          {errorMessage}
        </p>
      ) : null}

      {confirmClear ? (
        <div
          className={styles.queueConfirm}
          role="alertdialog"
          aria-label="确认清空队列"
          data-testid="queue-clear-confirm"
        >
          <p className={styles.queueConfirmText}>确定清空整个播放队列吗？</p>
          <div className={styles.queueConfirmActions}>
            <button
              type="button"
              className={styles.queueDangerButton}
              disabled={pending}
              data-testid="queue-clear-confirm-yes"
              onClick={() => {
                void runQueueCommand(() => clearQueue()).then(() => {
                  setConfirmClear(false)
                })
              }}
            >
              确认清空
            </button>
            <button
              type="button"
              className={styles.iconButton}
              disabled={pending}
              data-testid="queue-clear-confirm-no"
              onClick={() => {
                setConfirmClear(false)
              }}
            >
              取消
            </button>
          </div>
        </div>
      ) : null}

      {rows.length === 0 ? (
        <p className={styles.queueEmpty}>队列为空</p>
      ) : (
        <ul className={styles.queueList}>
          {rows.map((row) => {
            const active = currentIndex === row.index
            const canMoveUp = previousQueueIndex(row.index) != null
            const canMoveDown = nextQueueIndex(row.index, items.length) != null
            return (
              <li
                key={row.key}
                className={
                  active
                    ? `${styles.queueItem} ${styles.queueItemActive}`
                    : styles.queueItem
                }
                aria-current={active ? 'true' : undefined}
                data-testid={`queue-item-${row.index}`}
              >
                <span className={styles.queueIndex}>{row.index + 1}</span>
                <button
                  type="button"
                  className={styles.queueTitleButton}
                  title={row.title}
                  disabled={pending}
                  data-testid={`queue-play-${row.index}`}
                  onClick={() => {
                    void runQueueCommand(() => playQueueIndex(row.index))
                  }}
                >
                  <span className={styles.queueTitle}>{row.title}</span>
                </button>
                <div className={styles.queueItemActions}>
                  <button
                    type="button"
                    className={styles.queueIconButton}
                    aria-label={`播放第 ${row.index + 1} 首`}
                    disabled={pending}
                    data-testid={`queue-play-icon-${row.index}`}
                    onClick={() => {
                      void runQueueCommand(() => playQueueIndex(row.index))
                    }}
                  >
                    <Play size={14} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className={styles.queueIconButton}
                    aria-label={`上移 ${row.title}`}
                    disabled={pending || !canMoveUp}
                    data-testid={`queue-move-up-${row.index}`}
                    onClick={() => {
                      const to = previousQueueIndex(row.index)
                      if (to == null) {
                        return
                      }
                      void runQueueCommand(() => moveQueueItem(row.index, to))
                    }}
                  >
                    <ChevronUp size={14} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className={styles.queueIconButton}
                    aria-label={`下移 ${row.title}`}
                    disabled={pending || !canMoveDown}
                    data-testid={`queue-move-down-${row.index}`}
                    onClick={() => {
                      const to = nextQueueIndex(row.index, items.length)
                      if (to == null) {
                        return
                      }
                      void runQueueCommand(() => moveQueueItem(row.index, to))
                    }}
                  >
                    <ChevronDown size={14} aria-hidden />
                  </button>
                  <button
                    type="button"
                    className={styles.queueIconButton}
                    aria-label={`移除 ${row.title}`}
                    disabled={pending}
                    data-testid={`queue-remove-${row.index}`}
                    onClick={() => {
                      void runQueueCommand(() => removeQueueItem(row.index))
                    }}
                  >
                    <Trash2 size={14} aria-hidden />
                  </button>
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
