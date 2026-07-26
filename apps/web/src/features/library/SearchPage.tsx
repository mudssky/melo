import { useCallback } from 'react'
import { useOutletContext, useSearchParams } from 'react-router-dom'

import { useSearch } from '@/api/library'
import { EmptyState } from '@/components/EmptyState'
import { SearchField } from '@/components/SearchField'
import { TrackRow, TrackRowSkeleton } from '@/components/TrackRow'
import { VirtualList } from '@/components/VirtualList'
import {
  type LibraryOutletContext,
  songToTrackRow,
} from '@/features/library/LibraryLayout'
import { usePlaybackStore } from '@/stores/playbackStore'

import styles from './library.module.css'

/**
 * Search 视图：SearchField debounce + SmartQuery 结果列表。
 *
 * @returns 页面节点
 */
export function SearchPage() {
  const { openDetail, playNow, addToQueue, queueingSongId } =
    useOutletContext<LibraryOutletContext>()
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const [searchParams, setSearchParams] = useSearchParams()
  const query = searchParams.get('q') ?? ''

  const searchQuery = useSearch(query)

  /**
   * debounce 后的搜索提交：同步到 URL `?q=`。
   *
   * @param next 新 query
   */
  const handleSearch = useCallback(
    (next: string) => {
      const trimmed = next.trim()
      if (!trimmed) {
        setSearchParams({}, { replace: true })
        return
      }
      setSearchParams({ q: trimmed }, { replace: true })
    },
    [setSearchParams],
  )

  const items = searchQuery.data?.items ?? []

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
              onPlay={playNow}
              onAddToQueue={addToQueue}
              onOpenDetail={(track) => openDetail(track.id)}
            />
          )}
        />
      ) : null}
    </div>
  )
}
