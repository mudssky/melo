import { useOutletContext } from 'react-router-dom'

import { type LibrarySongSummary, useSongs } from '@/api/library'
import { EmptyLibraryState } from '@/components/EmptyState'
import { TrackRow, TrackRowSkeleton } from '@/components/TrackRow'
import { VirtualList } from '@/components/VirtualList'
import {
  type LibraryOutletContext,
  songToTrackRow,
} from '@/features/library/LibraryLayout'
import { usePlaybackStore } from '@/stores/playbackStore'

import styles from './library.module.css'

/**
 * Songs 视图：虚拟列表 + 无限分页 + 空/错态。
 *
 * @returns 页面节点
 */
export function SongsPage() {
  const { openDetail, playNow, addToQueue, queueingSongId } =
    useOutletContext<LibraryOutletContext>()
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const songsQuery = useSongs()

  const items: LibrarySongSummary[] =
    songsQuery.data?.pages.flatMap((page) => page.items) ?? []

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
          onPlay={playNow}
          onAddToQueue={addToQueue}
          onOpenDetail={(track) => openDetail(track.id)}
        />
      )}
    />
  )
}
