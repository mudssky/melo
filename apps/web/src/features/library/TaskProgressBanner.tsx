import {
  type RuntimeTaskSnapshot,
  runtimeTaskPhaseLabel,
  runtimeTaskProgressPercent,
  useRuntimeTaskBanner,
} from '@/api/tasks'

import styles from './TaskProgressBanner.module.css'

export type TaskProgressBannerViewProps = {
  /** 当前任务。 */
  task: RuntimeTaskSnapshot | null
  /** 是否可见。 */
  visible: boolean
  /** 关闭。 */
  onDismiss: () => void
  /** 查询错误。 */
  queryError?: string | null
}

/**
 * 扫库等 runtime 任务进度横幅（纯展示）。
 *
 * @param props 展示属性
 * @returns banner 节点或 null
 */
export function TaskProgressBannerView({
  task,
  visible,
  onDismiss,
  queryError = null,
}: TaskProgressBannerViewProps) {
  if (!visible && !queryError) {
    return null
  }

  if (!task && queryError) {
    return (
      <div
        className={`${styles.banner} ${styles.bannerMuted}`}
        role="status"
        data-testid="task-progress-banner"
        data-phase="query-error"
      >
        <span>任务状态：{queryError}</span>
      </div>
    )
  }

  if (!task || !visible) {
    return null
  }

  const percent = runtimeTaskProgressPercent(task)
  const phaseLabel = runtimeTaskPhaseLabel(task.phase)
  const isFailed = task.phase === 'failed'
  const isCompleted = task.phase === 'completed'
  const tone = isFailed
    ? styles.bannerError
    : isCompleted
      ? styles.bannerSuccess
      : styles.bannerActive

  return (
    <div
      className={`${styles.banner} ${tone}`}
      role="status"
      aria-live="polite"
      data-testid="task-progress-banner"
      data-phase={task.phase}
      data-task-id={task.task_id}
    >
      <div className={styles.main}>
        <div className={styles.titleRow}>
          <strong className={styles.phase}>{phaseLabel}</strong>
          <span className={styles.kind}>
            {task.kind === 'library_scan' ? '媒体库扫描' : task.kind}
          </span>
          {task.source_label ? (
            <span className={styles.source} title={task.source_label}>
              {task.source_label}
            </span>
          ) : null}
        </div>
        <div className={styles.counts} data-testid="task-progress-counts">
          已索引 {task.indexed_count}
          {task.discovered_count > 0 ? ` / 发现 ${task.discovered_count}` : ''}
          {task.queued_count > 0 ? ` · 入队 ${task.queued_count}` : ''}
          {percent != null ? ` · ${percent}%` : ''}
        </div>
        {task.current_item_name ? (
          <div className={styles.current} title={task.current_item_name}>
            当前：{task.current_item_name}
          </div>
        ) : null}
        {isFailed && task.last_error ? (
          <div className={styles.error} data-testid="task-progress-error">
            {task.last_error}
          </div>
        ) : null}
        {percent != null ? (
          <div
            className={styles.barTrack}
            aria-hidden
            data-testid="task-progress-bar"
          >
            <div className={styles.barFill} style={{ width: `${percent}%` }} />
          </div>
        ) : (
          <div
            className={`${styles.barTrack} ${styles.barIndeterminate}`}
            aria-hidden
            data-testid="task-progress-bar"
          />
        )}
      </div>
      {(isFailed || isCompleted) && (
        <button
          type="button"
          className={styles.dismiss}
          onClick={onDismiss}
          data-testid="task-progress-dismiss"
        >
          关闭
        </button>
      )}
    </div>
  )
}

/**
 * 挂载用容器：订阅 runtime task 并渲染横幅。
 *
 * @returns banner 节点
 */
export function TaskProgressBanner() {
  const { task, visible, dismiss, queryError } = useRuntimeTaskBanner()
  return (
    <TaskProgressBannerView
      task={task}
      visible={visible}
      onDismiss={dismiss}
      queryError={queryError}
    />
  )
}
