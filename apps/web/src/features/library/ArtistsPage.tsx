import { useArtists } from '@/api/library'
import { EmptyState } from '@/components/EmptyState'
import { TrackRowSkeleton } from '@/components/TrackRow'

import styles from './library.module.css'

/**
 * Artists 视图。
 *
 * @returns 页面节点
 */
export function ArtistsPage() {
  const artistsQuery = useArtists()

  if (artistsQuery.isLoading) {
    return <TrackRowSkeleton count={6} />
  }

  if (artistsQuery.isError) {
    return (
      <div
        className={`${styles.banner} ${styles.bannerError}`}
        role="alert"
        data-testid="artists-error"
      >
        <span>
          {artistsQuery.error instanceof Error
            ? artistsQuery.error.message
            : '加载艺术家失败'}
        </span>
        <button
          type="button"
          className={styles.retryBtn}
          onClick={() => {
            void artistsQuery.refetch()
          }}
        >
          重试
        </button>
      </div>
    )
  }

  const artists = artistsQuery.data ?? []
  if (artists.length === 0) {
    return (
      <EmptyState
        title="还没有艺术家"
        description="扫描媒体库后，会按元数据汇总艺术家。"
        hint="melo library scan <path>"
      />
    )
  }

  return (
    <ul
      className={styles.entityList}
      aria-label="艺术家列表"
      data-testid="artists-list"
    >
      {artists.map((artist) => (
        <li key={artist.id} className={styles.entityItem}>
          <p className={styles.entityName}>{artist.name}</p>
          <p className={styles.entityMeta}>#{artist.id}</p>
        </li>
      ))}
    </ul>
  )
}
