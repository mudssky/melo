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
 * 最小队列展开面板：只读列表 + 当前曲高亮。
 * 完整拖拽 CRUD 留给 playlist-queue 任务。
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
        <button
          type="button"
          className={styles.iconButton}
          aria-label="关闭队列"
          onClick={onClose}
        >
          关闭
        </button>
      </div>
      {rows.length === 0 ? (
        <p className={styles.queueEmpty}>队列为空</p>
      ) : (
        <ul className={styles.queueList}>
          {rows.map((row) => {
            const active = currentIndex === row.index
            return (
              <li
                key={row.key}
                className={
                  active
                    ? `${styles.queueItem} ${styles.queueItemActive}`
                    : styles.queueItem
                }
                aria-current={active ? 'true' : undefined}
              >
                <span className={styles.queueIndex}>{row.index + 1}</span>
                <span className={styles.queueTitle}>{row.title}</span>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
