import { useHealth } from '@/api/useHealth'
import { useT } from '@/i18n'

import styles from './ConnectionBadge.module.css'

/** 连接徽章可视状态。 */
export type ConnectionBadgeStatus = 'ok' | 'warn' | 'error'

type ConnectionBadgeProps = {
  /** 测试可强制指定状态；缺省时根据 health query 推导。 */
  status?: ConnectionBadgeStatus
  /** 附加 className。 */
  className?: string
}

/**
 * 根据 health query 推导连接状态。
 *
 * @param health useHealth 结果子集
 * @returns ok / warn / error
 */
export function deriveConnectionStatus(health: {
  isPending: boolean
  isError: boolean
  isSuccess: boolean
  data?: { status: string } | undefined
}): ConnectionBadgeStatus {
  if (health.isSuccess && health.data && health.data.status.length > 0) {
    return 'ok'
  }
  if (health.isPending) {
    return 'warn'
  }
  if (health.isError) {
    return 'error'
  }
  return 'error'
}

/**
 * 连接状态徽章：ok / warn / error，供 TopBar 或设置页复用。
 *
 * @param props 可选强制状态
 * @returns 徽章节点
 */
export function ConnectionBadge({ status, className }: ConnectionBadgeProps) {
  const health = useHealth()
  const { t } = useT('settings')
  const resolved = status ?? deriveConnectionStatus(health)

  const label =
    resolved === 'ok'
      ? t('statusOk')
      : resolved === 'warn'
        ? t('statusWarn')
        : t('statusError')

  const classNames = [
    styles.badge,
    resolved === 'ok' ? styles.ok : null,
    resolved === 'warn' ? styles.warn : null,
    resolved === 'error' ? styles.error : null,
    className,
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <span
      className={classNames}
      data-testid="connection-badge"
      data-status={resolved}
      role="status"
      aria-live="polite"
    >
      <span className={styles.dot} aria-hidden="true" />
      <span>{label}</span>
    </span>
  )
}
