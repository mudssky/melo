import { useEffect, useId, useRef } from 'react'

import styles from './playlists.module.css'

export type ConfirmationDialogProps = {
  /** 是否打开。 */
  open: boolean
  /** 标题。 */
  title: string
  /** 说明正文。 */
  description: string
  /** 确认按钮文案。 */
  confirmLabel?: string
  /** 取消按钮文案。 */
  cancelLabel?: string
  /** 是否危险操作（危险按钮单独分区）。 */
  danger?: boolean
  /** 确认进行中。 */
  pending?: boolean
  /** 关闭/取消。 */
  onCancel: () => void
  /** 确认。 */
  onConfirm: () => void
}

/**
 * 通用确认对话框；危险操作将确认按钮放在左侧独立区。
 *
 * @param props 组件属性
 * @returns 对话框节点；关闭时返回 null
 */
export function ConfirmationDialog({
  open,
  title,
  description,
  confirmLabel = '确认',
  cancelLabel = '取消',
  danger = false,
  pending = false,
  onCancel,
  onConfirm,
}: ConfirmationDialogProps) {
  const titleId = useId()
  const descriptionId = useId()
  const confirmRef = useRef<HTMLButtonElement | null>(null)

  useEffect(() => {
    if (!open) {
      return
    }
    confirmRef.current?.focus()

    /**
     * Esc 关闭对话框。
     *
     * @param event 键盘事件
     * @returns 无
     */
    const onKeyDown = (event: KeyboardEvent): void => {
      if (event.key === 'Escape') {
        event.preventDefault()
        onCancel()
      }
    }

    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
    }
  }, [open, onCancel])

  if (!open) {
    return null
  }

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="关闭确认对话框"
        data-testid="confirmation-dialog-backdrop"
        onClick={onCancel}
      />
      <div className={styles.dialogLayer}>
        <div
          className={styles.dialog}
          role="alertdialog"
          aria-modal="true"
          aria-labelledby={titleId}
          aria-describedby={descriptionId}
          data-testid="confirmation-dialog"
        >
          <h2 id={titleId} className={styles.dialogTitle}>
            {title}
          </h2>
          <p id={descriptionId} className={styles.dialogBody}>
            {description}
          </p>
          <div
            className={`${styles.dialogActions} ${danger ? styles.dialogActionsDanger : ''}`}
          >
            {danger ? (
              <button
                ref={confirmRef}
                type="button"
                className={styles.dangerBtn}
                disabled={pending}
                data-testid="confirmation-confirm"
                onClick={onConfirm}
              >
                {pending ? '处理中…' : confirmLabel}
              </button>
            ) : null}
            <div className={styles.dialogActionsRight}>
              <button
                type="button"
                className={styles.secondaryBtn}
                disabled={pending}
                data-testid="confirmation-cancel"
                onClick={onCancel}
              >
                {cancelLabel}
              </button>
              {!danger ? (
                <button
                  ref={confirmRef}
                  type="button"
                  className={styles.primaryBtn}
                  disabled={pending}
                  data-testid="confirmation-confirm"
                  onClick={onConfirm}
                >
                  {pending ? '处理中…' : confirmLabel}
                </button>
              ) : null}
            </div>
          </div>
        </div>
      </div>
    </>
  )
}
