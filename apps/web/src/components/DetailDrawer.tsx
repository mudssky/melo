import { X } from 'lucide-react'
import { useEffect, useId, useRef, useState } from 'react'

import {
  fetchSongLyrics,
  type LibraryLyricsResponse,
  type LibrarySongDetail,
  songArtworkUrl,
} from '@/api/library'
import { formatDuration } from '@/components/TrackRow'
import { CoverArt } from '@/features/player/CoverArt'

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
 * 从详情与 lyrics API 响应中挑出可展示的纯文本。
 *
 * @param detail 详情
 * @param lyrics 歌词 API 响应
 * @returns 纯文本或 null
 */
export function resolveLyricsPlainText(
  detail: LibrarySongDetail | null,
  lyrics: LibraryLyricsResponse | null,
): string | null {
  const fromDetail = detail?.lyrics?.trim()
  if (fromDetail) {
    return fromDetail
  }
  const plain = lyrics?.plain?.trim() || lyrics?.lyrics?.trim()
  if (plain) {
    return plain
  }
  if (lyrics?.timed && lyrics.timed.length > 0) {
    return lyrics.timed.map((line) => line.text).join('\n')
  }
  return null
}

/**
 * 右侧曲目详情抽屉（封面 / 元数据 / 歌词只读）。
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
  const [lyrics, setLyrics] = useState<LibraryLyricsResponse | null>(null)
  const [lyricsLoading, setLyricsLoading] = useState(false)
  const [lyricsError, setLyricsError] = useState<string | null>(null)

  useEffect(() => {
    if (!open) {
      return
    }
    closeRef.current?.focus()
    /**
     * Escape 关闭抽屉。
     *
     * @param event 键盘事件
     */
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        onClose()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
    }
  }, [open, onClose])

  useEffect(() => {
    if (!open || !detail?.id) {
      setLyrics(null)
      setLyricsError(null)
      setLyricsLoading(false)
      return
    }

    // 详情已有 plain 文本时不必再请求；仍可在无词时拉 API 补 timed/plain
    if (detail.lyrics?.trim()) {
      setLyrics(null)
      setLyricsError(null)
      setLyricsLoading(false)
      return
    }

    let cancelled = false
    setLyricsLoading(true)
    setLyricsError(null)
    void fetchSongLyrics(detail.id)
      .then((response) => {
        if (!cancelled) {
          setLyrics(response)
          setLyricsLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (!cancelled) {
          setLyrics(null)
          setLyricsLoading(false)
          setLyricsError(
            error instanceof Error ? error.message : '加载歌词失败',
          )
        }
      })

    return () => {
      cancelled = true
    }
  }, [open, detail?.id, detail?.lyrics])

  if (!open) {
    return null
  }

  const plainText = resolveLyricsPlainText(detail, lyrics)
  const timedLines =
    !detail?.lyrics?.trim() && lyrics?.timed && lyrics.timed.length > 0
      ? lyrics.timed
      : null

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
              <section
                className={styles.coverSection}
                data-testid="detail-cover"
              >
                <CoverArt
                  title={detail.title}
                  src={songArtworkUrl(detail.id)}
                  mini={false}
                />
              </section>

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
                      {lyrics?.lyrics_source_kind ||
                        detail.lyrics_source_kind ||
                        '—'}
                    </dd>
                  </div>
                </dl>
              </section>

              <section>
                <h3 className={styles.sectionTitle}>歌词（只读）</h3>
                {lyricsLoading ? (
                  <p
                    className={styles.emptyLyrics}
                    data-testid="lyrics-loading"
                  >
                    正在加载歌词…
                  </p>
                ) : null}
                {lyricsError ? (
                  <div
                    className={styles.error}
                    role="alert"
                    data-testid="lyrics-error"
                  >
                    <p>{lyricsError}</p>
                    <button
                      type="button"
                      className={styles.secondaryBtn}
                      onClick={() => {
                        if (!detail?.id) {
                          return
                        }
                        setLyricsLoading(true)
                        setLyricsError(null)
                        void fetchSongLyrics(detail.id)
                          .then((response) => {
                            setLyrics(response)
                            setLyricsLoading(false)
                          })
                          .catch((error: unknown) => {
                            setLyricsLoading(false)
                            setLyricsError(
                              error instanceof Error
                                ? error.message
                                : '加载歌词失败',
                            )
                          })
                      }}
                      data-testid="lyrics-retry"
                    >
                      重试
                    </button>
                  </div>
                ) : null}
                {!lyricsLoading && !lyricsError && timedLines ? (
                  <ol className={styles.timedLyrics} data-testid="lyrics-timed">
                    {timedLines.map((line) => (
                      <li key={`${line.timestamp_seconds}-${line.text}`}>
                        <span className={styles.timedStamp}>
                          {line.timestamp_seconds.toFixed(1)}s
                        </span>
                        <span>{line.text}</span>
                      </li>
                    ))}
                  </ol>
                ) : null}
                {!lyricsLoading && !lyricsError && !timedLines && plainText ? (
                  <pre className={styles.lyrics} data-testid="lyrics-plain">
                    {plainText}
                  </pre>
                ) : null}
                {!lyricsLoading && !lyricsError && !timedLines && !plainText ? (
                  <p className={styles.emptyLyrics} data-testid="lyrics-empty">
                    暂无歌词
                  </p>
                ) : null}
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
