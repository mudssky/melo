import { useCallback, useMemo, useState } from 'react'
import { NavLink, Outlet } from 'react-router-dom'

import {
  type LibrarySongSummary,
  useAddToQueue,
  useSongDetail,
  useStats,
} from '@/api/library'
import { DetailDrawer } from '@/components/DetailDrawer'
import type { TrackRowData } from '@/components/TrackRow'
import { executePlayNow } from '@/features/player/playNow'

import styles from './library.module.css'

/** Library 子路由 Tab。 */
const LIBRARY_TABS = [
  { to: '/library/songs', label: 'Songs' },
  { to: '/library/artists', label: 'Artists' },
  { to: '/library/albums', label: 'Albums' },
  { to: '/library/search', label: 'Search' },
] as const

/**
 * 将歌曲摘要映射为 TrackRow 数据。
 *
 * @param song 歌曲摘要
 * @returns TrackRow 数据
 */
export function songToTrackRow(song: LibrarySongSummary): TrackRowData {
  return {
    id: song.id,
    title: song.title,
    artist: song.artist ?? null,
    durationSeconds: song.duration_seconds ?? null,
  }
}

export type LibraryOutletContext = {
  /** 打开详情抽屉。 */
  openDetail: (songId: number) => void
  /** 立即播放（Insert-as-current）。 */
  playNow: (track: TrackRowData) => void
  /** 加入队列（不自动播放）。 */
  addToQueue: (track: TrackRowData) => void
  /** 当前正在入队或点播的 song id。 */
  queueingSongId: number | null
  /** 状态条消息。 */
  statusMessage: string | null
  /** 状态条是否为错误。 */
  statusIsError: boolean
  /** 设置状态条。 */
  setStatus: (message: string | null, isError?: boolean) => void
}

/**
 * 媒体库布局：Tab + 统计 + 详情抽屉 + 状态条。
 *
 * @returns 布局节点
 */
export function LibraryLayout() {
  const statsQuery = useStats()
  const addToQueueMutation = useAddToQueue()
  const [detailSongId, setDetailSongId] = useState<number | null>(null)
  const [statusMessage, setStatusMessage] = useState<string | null>(null)
  const [statusIsError, setStatusIsError] = useState(false)
  const [queueingSongId, setQueueingSongId] = useState<number | null>(null)

  const detailQuery = useSongDetail(detailSongId)

  /**
   * 更新状态条。
   *
   * @param message 文案；null 清除
   * @param isError 是否错误样式
   */
  const setStatus = useCallback((message: string | null, isError = false) => {
    setStatusMessage(message)
    setStatusIsError(isError)
  }, [])

  /**
   * 打开详情。
   *
   * @param songId 歌曲 ID
   */
  const openDetail = useCallback((songId: number) => {
    setDetailSongId(songId)
  }, [])

  /**
   * 加入队列。
   *
   * @param track 曲目
   */
  const addToQueue = useCallback(
    (track: TrackRowData) => {
      setQueueingSongId(track.id)
      addToQueueMutation.mutate(
        { songId: track.id, title: track.title },
        {
          onSuccess: (snapshot) => {
            setStatus(`已加入队列 · 当前队列 ${snapshot.queue_len} 首`, false)
            setQueueingSongId(null)
          },
          onError: (error) => {
            setStatus(
              error instanceof Error
                ? `加入队列失败：${error.message}`
                : '加入队列失败',
              true,
            )
            setQueueingSongId(null)
          },
        },
      )
    },
    [addToQueueMutation, setStatus],
  )

  /**
   * 立即播放（Insert-as-current）。
   *
   * @param track 曲目
   */
  const playNow = useCallback(
    (track: TrackRowData) => {
      setQueueingSongId(track.id)
      void executePlayNow(track.id, track.title)
        .then((snapshot) => {
          const title = snapshot.current_song?.title ?? track.title
          setStatus(`正在播放 · ${title}`, false)
          setQueueingSongId(null)
        })
        .catch((error: unknown) => {
          setStatus(
            error instanceof Error ? `播放失败：${error.message}` : '播放失败',
            true,
          )
          setQueueingSongId(null)
        })
    },
    [setStatus],
  )

  const outletContext = useMemo<LibraryOutletContext>(
    () => ({
      openDetail,
      playNow,
      addToQueue,
      queueingSongId,
      statusMessage,
      statusIsError,
      setStatus,
    }),
    [
      openDetail,
      playNow,
      addToQueue,
      queueingSongId,
      statusMessage,
      statusIsError,
      setStatus,
    ],
  )

  const statsText = statsQuery.isSuccess
    ? `${statsQuery.data.songs} 首 · ${statsQuery.data.artists} 位艺术家 · ${statsQuery.data.albums} 张专辑`
    : statsQuery.isLoading
      ? '统计加载中…'
      : '统计暂不可用'

  return (
    <section className={styles.page} data-testid="library-layout">
      <header className={styles.header}>
        <div className={styles.titleBlock}>
          <h1 className={styles.title}>Library</h1>
          <p className={styles.stats} data-testid="library-stats">
            {statsText}
          </p>
        </div>
      </header>

      <nav className={styles.tabs} aria-label="媒体库视图">
        {LIBRARY_TABS.map((tab) => (
          <NavLink
            key={tab.to}
            to={tab.to}
            className={({ isActive }) =>
              isActive ? `${styles.tab} ${styles.tabActive}` : styles.tab
            }
            end
          >
            {tab.label}
          </NavLink>
        ))}
      </nav>

      {statusMessage ? (
        <div
          className={`${styles.banner} ${statusIsError ? styles.bannerError : styles.bannerSuccess}`}
          role="status"
          aria-live="polite"
          data-testid="library-status"
        >
          <span>{statusMessage}</span>
          <button
            type="button"
            className={styles.retryBtn}
            onClick={() => setStatus(null)}
          >
            关闭
          </button>
        </div>
      ) : null}

      <div className={styles.content}>
        <Outlet context={outletContext} />
      </div>

      <DetailDrawer
        open={detailSongId != null}
        onClose={() => setDetailSongId(null)}
        detail={detailQuery.data ?? null}
        loading={detailQuery.isLoading || detailQuery.isFetching}
        errorMessage={
          detailQuery.isError
            ? detailQuery.error instanceof Error
              ? detailQuery.error.message
              : '加载详情失败'
            : null
        }
        onRetry={() => {
          void detailQuery.refetch()
        }}
        onAddToQueue={() => {
          if (!detailQuery.data) {
            return
          }
          addToQueue({
            id: detailQuery.data.id,
            title: detailQuery.data.title,
            durationSeconds: detailQuery.data.duration_seconds ?? null,
          })
        }}
        queuePending={queueingSongId != null && queueingSongId === detailSongId}
      />
    </section>
  )
}
