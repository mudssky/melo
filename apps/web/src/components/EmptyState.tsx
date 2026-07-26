import { Library } from 'lucide-react'
import type { ReactNode } from 'react'

import styles from './EmptyState.module.css'

export type EmptyStateProps = {
  /** 主标题。 */
  title: string
  /** 说明文案。 */
  description?: string
  /** 等宽提示（如 CLI 命令）。 */
  hint?: string
  /** 可选操作区（按钮等）。 */
  action?: ReactNode
  /** 自定义图标；默认 Library。 */
  icon?: ReactNode
}

/**
 * 空态占位：无库 / 无搜索结果时使用。
 *
 * @param props 组件属性
 * @returns 空态节点
 */
export function EmptyState({
  title,
  description,
  hint,
  action,
  icon,
}: EmptyStateProps) {
  return (
    <div className={styles.root} data-testid="empty-state" role="status">
      <div className={styles.icon} aria-hidden>
        {icon ?? <Library size={22} />}
      </div>
      <h2 className={styles.title}>{title}</h2>
      {description ? <p className={styles.description}>{description}</p> : null}
      {hint ? <p className={styles.hint}>{hint}</p> : null}
      {action ? <div>{action}</div> : null}
    </div>
  )
}

/**
 * 空库默认文案。
 *
 * @param props 组件属性
 * @param props.onRetry 可选重试回调
 * @returns EmptyState 节点
 */
export function EmptyLibraryState({ onRetry }: { onRetry?: () => void }) {
  const action = onRetry ? (
    <button
      type="button"
      className={styles.action}
      onClick={onRetry}
      data-testid="empty-retry"
    >
      重新加载
    </button>
  ) : null

  if (action) {
    return (
      <EmptyState
        title="媒体库还是空的"
        description="先在本机扫描一次媒体目录，WebUI 才能列出歌曲。"
        hint="melo library scan <path>"
        action={action}
      />
    )
  }

  return (
    <EmptyState
      title="媒体库还是空的"
      description="先在本机扫描一次媒体目录，WebUI 才能列出歌曲。"
      hint="melo library scan <path>"
    />
  )
}
