import { X } from 'lucide-react'
import { useEffect, useId, useRef } from 'react'

import type { LibrarySongDetail } from '@/api/library'
import { formatDuration } from '@/components/TrackRow'

import styles from './DetailDrawer.module.css'

export type DetailDrawerProps = {
  /** 是否打开。 */
  open: boolean
  /** 关闭回调。 */
  onClose: () => void
  /** 详情数据；加载中可为 null。 */
  detail: LibrarySongDetail | null
  /** 加载中。 */
  loading?: boolean
  /** 错误信息。 */
  errorMessage?: string | null
  /** 加入队列。 */
  onAddToQueue?: () => void
  /** 入队进行中。 */
  queuePending?: boolean
  /** 重试加载。 */
  onRetry?: () => void
}

/**
 * 右侧曲目详情抽屉（元数据 / 歌词只读）。
 *
 * @param props 组件属性
 * @returns 抽屉节点；关闭时返回 null
 */
export function DetailDrawer({
  open,
  onClose,
  detail,
  loading = false,
  errorMessage = null,
  onAddToQueue,
  queuePending = false,
  onRetry,
}: DetailDrawerProps) {
  const titleId = useId()
  const closeRef = useRef<HTMLButtonElement | null>(null)

  useEffect(() => {
    if (!open) {
      return
    }
    closeRef.current?.focus()

    /**
     * Esc 关闭抽屉。
     *
     * @param event 键盘事件
     */
    function handleKeyDown(event: KeyboardEvent) {
      if (event.key === 'Escape') {
        onClose()
      }
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [open, onClose])

  if (!open) {
    return null
  }

  return (
    <>
      <button
        type="button"
        className={styles.backdrop}
        aria-label="关闭详情"
        onClick={onClose}
        data-testid="detail-drawer-backdrop"
      />
      <aside
        className={styles.panel}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        data-testid="detail-drawer"
      >
        <header className={styles.header}>
          <div>
            <h2 id={titleId} className={styles.title}>
              {detail?.title ?? (loading ? '加载中…' : '曲目详情')}
            </h2>
            {detail?.path ? (
              <p className={styles.subtitle} title={detail.path}>
                {detail.path}
              </p>
            ) : null}
          </div>
          <button
            ref={closeRef}
            type="button"
            className={styles.close}
            onClick={onClose}
            aria-label="关闭"
            data-testid="detail-drawer-close"
          >
            <X size={18} aria-hidden />
          </button>
        </header>

        <div className={styles.body}>
          {errorMessage ? (
            <div className={styles.error} role="alert">
              <p>{errorMessage}</p>
              {onRetry ? (
                <button
                  type="button"
                  className={styles.secondaryBtn}
                  onClick={onRetry}
                >
                  重试
                </button>
              ) : null}
            </div>
          ) : null}

          {loading && !detail ? (
            <p className={styles.emptyLyrics}>正在加载元数据…</p>
          ) : null}

          {detail ? (
            <>
              <section>
                <h3 className={styles.sectionTitle}>元数据</h3>
                <dl className={styles.metaList}>
                  <div className={styles.metaRow}>
                    <dt className={styles.metaKey}>ID</dt>
                    <dd className={styles.metaValue}>{detail.id}</dd>
                  </div>
                  <div className={styles.metaRow}>
                    <dt className={styles.metaKey}>时长</dt>
                    <dd className={styles.metaValue}>
                      {formatDuration(detail.duration_seconds)}
                    </dd>
                  </div>
                  <div className={styles.metaRow}>
                    <dt className={styles.metaKey}>歌词来源</dt>
                    <dd className={styles.metaValue}>
                      {detail.lyrics_source_kind || '—'}
                    </dd>
                  </div>
                </dl>
              </section>

              <section>
                <h3 className={styles.sectionTitle}>歌词（只读）</h3>
                {detail.lyrics ? (
                  <pre className={styles.lyrics}>{detail.lyrics}</pre>
                ) : (
                  <p className={styles.emptyLyrics}>暂无歌词</p>
                )}
              </section>
            </>
          ) : null}
        </div>

        <footer className={styles.footer}>
          <button
            type="button"
            className={styles.primaryBtn}
            onClick={onAddToQueue}
            disabled={!detail || queuePending}
            data-testid="detail-add-queue"
          >
            {queuePending ? '加入中…' : '加入队列'}
          </button>
          <button
            type="button"
            className={styles.secondaryBtn}
            onClick={onClose}
          >
            关闭
          </button>
        </footer>
      </aside>
    </>
  )
}
