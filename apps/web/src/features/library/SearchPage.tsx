import { useCallback, useMemo, useState } from 'react'
import { useOutletContext, useSearchParams } from 'react-router-dom'

import { useSearch } from '@/api/library'
import { addSongsToPlaylist, usePlaylists } from '@/api/playlist'
import { addQueueItems } from '@/api/queue'
import { EmptyState } from '@/components/EmptyState'
import { SearchField } from '@/components/SearchField'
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
 * Search 视图：SearchField debounce + SmartQuery 结果列表 + 多选批量。
 *
 * @returns 页面节点
 */
export function SearchPage() {
  const { openDetail, playNow, addToQueue, queueingSongId, setStatus } =
    useOutletContext<LibraryOutletContext>()
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const [searchParams, setSearchParams] = useSearchParams()
  const query = searchParams.get('q') ?? ''

  const searchQuery = useSearch(query)
  const playlistsQuery = usePlaylists()

  const [selected, setSelected] = useState<Set<number>>(() => new Set())
  const [targetPlaylist, setTargetPlaylist] = useState('')
  const [batchPending, setBatchPending] = useState(false)

  /**
   * debounce 后的搜索提交：同步到 URL `?q=`，并清空选择。
   *
   * @param next 新 query
   */
  const handleSearch = useCallback(
    (next: string) => {
      const trimmed = next.trim()
      setSelected(new Set())
      if (!trimmed) {
        setSearchParams({}, { replace: true })
        return
      }
      setSearchParams({ q: trimmed }, { replace: true })
    },
    [setSearchParams],
  )

  const items = searchQuery.data?.items ?? []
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

  const handleToggle = useCallback((songId: number) => {
    setSelected((prev) => toggleSongSelection(prev, songId))
  }, [])

  const handleSelectAllPage = useCallback(() => {
    setSelected(selectAllSongIds(pageIds))
  }, [pageIds])

  const handleClear = useCallback(() => {
    setSelected(new Set())
  }, [])

  const handleBatchAddQueue = useCallback(async () => {
    if (selected.size === 0 || batchPending) {
      return
    }
    setBatchPending(true)
    try {
      const { ids, truncated } = clampBatchSongIds([...selected])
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

  return (
    <div data-testid="search-page">
      <SearchField value={query} onSearch={handleSearch} />

      {!query.trim() ? (
        <EmptyState
          title="开始搜索"
          description="输入关键词，对接 daemon SmartQuery（与 CLI 语义一致）。"
        />
      ) : null}

      {query.trim() && searchQuery.isLoading ? (
        <TrackRowSkeleton count={8} />
      ) : null}

      {query.trim() && searchQuery.isError ? (
        <div
          className={`${styles.banner} ${styles.bannerError}`}
          role="alert"
          data-testid="search-error"
        >
          <span>
            {searchQuery.error instanceof Error
              ? searchQuery.error.message
              : '搜索失败'}
          </span>
          <button
            type="button"
            className={styles.retryBtn}
            onClick={() => {
              void searchQuery.refetch()
            }}
            data-testid="search-retry"
          >
            重试
          </button>
        </div>
      ) : null}

      {query.trim() && searchQuery.isSuccess && items.length === 0 ? (
        <EmptyState
          title="没有匹配结果"
          description={`没有找到与「${query.trim()}」相关的歌曲。`}
        />
      ) : null}

      {query.trim() && items.length > 0 ? (
        <div className={styles.listWithBatch}>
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
            ariaLabel="搜索结果"
            estimateSize={64}
            height={520}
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
      ) : null}
    </div>
  )
}
