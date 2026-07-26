import { useCallback, useMemo, useState } from 'react'
import { useOutletContext } from 'react-router-dom'

import { type LibrarySongSummary, useSongs } from '@/api/library'
import { addSongsToPlaylist, usePlaylists } from '@/api/playlist'
import { addQueueItems } from '@/api/queue'
import { EmptyLibraryState } from '@/components/EmptyState'
import { TrackRow, TrackRowSkeleton } from '@/components/TrackRow'
import { VirtualList } from '@/components/VirtualList'
import { BatchSelectionBar } from '@/features/library/BatchSelectionBar'
import {
  buildQueueItemsForSongs,
  clampBatchSongIds,
  formatBatchResultMessage,
  selectAllSongIds,
  toggleSongSelection,
} from '@/features/library/batchSelection'
import {
  type LibraryOutletContext,
  songToTrackRow,
} from '@/features/library/LibraryLayout'
import { usePlaybackStore } from '@/stores/playbackStore'

import styles from './library.module.css'

/**
 * Songs 视图：虚拟列表 + 无限分页 + 多选批量入队/入歌单。
 *
 * @returns 页面节点
 */
export function SongsPage() {
  const { openDetail, playNow, addToQueue, queueingSongId, setStatus } =
    useOutletContext<LibraryOutletContext>()
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const songsQuery = useSongs()
  const playlistsQuery = usePlaylists()

  const [selected, setSelected] = useState<Set<number>>(() => new Set())
  const [targetPlaylist, setTargetPlaylist] = useState('')
  const [batchPending, setBatchPending] = useState(false)

  const items: LibrarySongSummary[] =
    songsQuery.data?.pages.flatMap((page) => page.items) ?? []

  const pageIds = useMemo(() => items.map((song) => song.id), [items])
  const titleById = useMemo(() => {
    const map = new Map<number, string>()
    for (const song of items) {
      map.set(song.id, song.title)
    }
    return map
  }, [items])

  const staticPlaylists = useMemo(() => {
    const list = Array.isArray(playlistsQuery.data) ? playlistsQuery.data : []
    return list.filter((playlist) => playlist.kind === 'static')
  }, [playlistsQuery.data])

  /**
   * 切换单行选择。
   *
   * @param songId 歌曲 id
   */
  const handleToggle = useCallback((songId: number) => {
    setSelected((prev) => toggleSongSelection(prev, songId))
  }, [])

  /**
   * 全选当前已加载页。
   */
  const handleSelectAllPage = useCallback(() => {
    setSelected(selectAllSongIds(pageIds))
  }, [pageIds])

  /**
   * 清除选择。
   */
  const handleClear = useCallback(() => {
    setSelected(new Set())
  }, [])

  /**
   * 批量入队（不 play / 不 select）。
   */
  const handleBatchAddQueue = useCallback(async () => {
    if (selected.size === 0 || batchPending) {
      return
    }
    setBatchPending(true)
    try {
      const rawIds = [...selected]
      const { ids, truncated } = clampBatchSongIds(rawIds)
      const { items: queueItems, failures } = await buildQueueItemsForSongs(
        ids,
        titleById,
      )
      if (queueItems.length === 0) {
        setStatus(
          formatBatchResultMessage(
            0,
            failures.length,
            failures[0]?.message,
            truncated,
          ),
          true,
        )
        return
      }
      const snapshot = await addQueueItems(queueItems)
      setStatus(
        `${formatBatchResultMessage(
          queueItems.length,
          failures.length,
          failures[0]?.message,
          truncated,
        )} · 队列 ${snapshot.queue_len} 首`,
        failures.length > 0,
      )
      setSelected(new Set())
    } catch (error) {
      setStatus(
        error instanceof Error
          ? `批量入队失败：${error.message}`
          : '批量入队失败',
        true,
      )
    } finally {
      setBatchPending(false)
    }
  }, [batchPending, selected, setStatus, titleById])

  /**
   * 批量加入静态歌单。
   */
  const handleBatchAddPlaylist = useCallback(async () => {
    if (selected.size === 0 || !targetPlaylist || batchPending) {
      return
    }
    setBatchPending(true)
    try {
      const { ids, truncated } = clampBatchSongIds([...selected])
      const result = await addSongsToPlaylist(targetPlaylist, ids)
      setStatus(
        `${formatBatchResultMessage(ids.length, 0, undefined, truncated)} · 已加入「${result.name}」`,
        false,
      )
      setSelected(new Set())
    } catch (error) {
      setStatus(
        error instanceof Error
          ? `加入歌单失败：${error.message}`
          : '加入歌单失败',
        true,
      )
    } finally {
      setBatchPending(false)
    }
  }, [batchPending, selected, setStatus, targetPlaylist])

  if (songsQuery.isLoading) {
    return <TrackRowSkeleton count={10} />
  }

  if (songsQuery.isError) {
    return (
      <div
        className={`${styles.banner} ${styles.bannerError}`}
        role="alert"
        data-testid="songs-error"
      >
        <span>
          {songsQuery.error instanceof Error
            ? songsQuery.error.message
            : '加载歌曲失败'}
        </span>
        <button
          type="button"
          className={styles.retryBtn}
          onClick={() => {
            void songsQuery.refetch()
          }}
          data-testid="songs-retry"
        >
          重试
        </button>
      </div>
    )
  }

  if (items.length === 0) {
    return (
      <EmptyLibraryState
        onRetry={() => {
          void songsQuery.refetch()
        }}
      />
    )
  }

  return (
    <div className={styles.listWithBatch} data-testid="songs-page">
      <BatchSelectionBar
        selectedCount={selected.size}
        pageCount={pageIds.length}
        pending={batchPending}
        staticPlaylists={staticPlaylists}
        targetPlaylist={targetPlaylist}
        onTargetPlaylistChange={setTargetPlaylist}
        onSelectAllPage={handleSelectAllPage}
        onClear={handleClear}
        onAddToQueue={() => {
          void handleBatchAddQueue()
        }}
        onAddToPlaylist={() => {
          void handleBatchAddPlaylist()
        }}
      />
      <VirtualList
        items={items}
        ariaLabel="歌曲列表"
        estimateSize={64}
        height={560}
        hasMore={Boolean(songsQuery.hasNextPage)}
        onEndReached={() => {
          if (songsQuery.hasNextPage && !songsQuery.isFetchingNextPage) {
            void songsQuery.fetchNextPage()
          }
        }}
        getItemKey={(song) => song.id}
        renderItem={(song) => (
          <TrackRow
            track={songToTrackRow(song)}
            active={currentSongId === song.id}
            queuePending={queueingSongId === song.id}
            selectable
            selected={selected.has(song.id)}
            onToggleSelect={(track) => {
              handleToggle(track.id)
            }}
            onPlay={playNow}
            onAddToQueue={addToQueue}
            onOpenDetail={(track) => openDetail(track.id)}
          />
        )}
      />
    </div>
  )
}
