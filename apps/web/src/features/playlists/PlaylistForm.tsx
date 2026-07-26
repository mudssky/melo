import { useEffect, useId, useRef, useState } from 'react'

import styles from './playlists.module.css'

export type PlaylistFormProps = {
  /** 是否打开。 */
  open: boolean
  /** 标题。 */
  title: string
  /** 提交按钮文案。 */
  submitLabel?: string
  /** 初始名称。 */
  initialName?: string
  /** 初始描述。 */
  initialDescription?: string
  /** 是否显示描述字段。 */
  showDescription?: boolean
  /** 提交进行中。 */
  pending?: boolean
  /** 错误信息。 */
  errorMessage?: string | null
  /** 关闭。 */
  onClose: () => void
  /** 提交。 */
  onSubmit: (values: { name: string; description?: string }) => void
}

/**
 * 创建/重命名歌单表单（模态）。
 *
 * @param props 组件属性
 * @returns 表单节点；关闭时返回 null
 */
export function PlaylistForm({
  open,
  title,
  submitLabel = '保存',
  initialName = '',
  initialDescription = '',
  showDescription = false,
  pending = false,
  errorMessage = null,
  onClose,
  onSubmit,
}: PlaylistFormProps) {
  const titleId = useId()
  const nameId = useId()
  const descId = useId()
  const nameRef = useRef<HTMLInputElement | null>(null)
  const [name, setName] = useState(initialName)
  const [description, setDescription] = useState(initialDescription)

  useEffect(() => {
    if (!open) {
      return
    }
    setName(initialName)
    setDescription(initialDescription)
    // 打开时聚焦名称输入，避免 autoFocus 属性
    queueMicrotask(() => {
      nameRef.current?.focus()
    })
  }, [open, initialName, initialDescription])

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

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="关闭表单"
        data-testid="playlist-form-backdrop"
        onClick={onClose}
      />
      <div className={styles.dialogLayer}>
        <form
          className={styles.dialog}
          role="dialog"
          aria-modal="true"
          aria-labelledby={titleId}
          data-testid="playlist-form"
          onSubmit={(event) => {
            event.preventDefault()
            const trimmed = name.trim()
            if (trimmed.length === 0 || pending) {
              return
            }
            if (showDescription) {
              const desc = description.trim()
              onSubmit({
                name: trimmed,
                ...(desc.length > 0 ? { description: desc } : {}),
              })
              return
            }
            onSubmit({ name: trimmed })
          }}
        >
          <h2 id={titleId} className={styles.dialogTitle}>
            {title}
          </h2>
          <div className={styles.field}>
            <label className={styles.fieldLabel} htmlFor={nameId}>
              名称
            </label>
            <input
              ref={nameRef}
              id={nameId}
              className={styles.fieldInput}
              value={name}
              required
              maxLength={120}
              disabled={pending}
              data-testid="playlist-form-name"
              onChange={(event) => {
                setName(event.target.value)
              }}
            />
          </div>
          {showDescription ? (
            <div className={styles.field}>
              <label className={styles.fieldLabel} htmlFor={descId}>
                描述（可选）
              </label>
              <input
                id={descId}
                className={styles.fieldInput}
                value={description}
                maxLength={240}
                disabled={pending}
                data-testid="playlist-form-description"
                onChange={(event) => {
                  setDescription(event.target.value)
                }}
              />
            </div>
          ) : null}
          {errorMessage ? (
            <p className={styles.bannerError} role="alert">
              {errorMessage}
            </p>
          ) : null}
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
              type="submit"
              className={styles.primaryBtn}
              disabled={pending || name.trim().length === 0}
              data-testid="playlist-form-submit"
            >
              {pending ? '保存中…' : submitLabel}
            </button>
          </div>
        </form>
      </div>
    </>
  )
}
