import { useAlbums } from '@/api/library'
import { EmptyState } from '@/components/EmptyState'
import { TrackRowSkeleton } from '@/components/TrackRow'

import styles from './library.module.css'

/**
 * Albums 视图。
 *
 * @returns 页面节点
 */
export function AlbumsPage() {
  const albumsQuery = useAlbums()

  if (albumsQuery.isLoading) {
    return <TrackRowSkeleton count={6} />
  }

  if (albumsQuery.isError) {
    return (
      <div
        className={`${styles.banner} ${styles.bannerError}`}
        role="alert"
        data-testid="albums-error"
      >
        <span>
          {albumsQuery.error instanceof Error
            ? albumsQuery.error.message
            : '加载专辑失败'}
        </span>
        <button
          type="button"
          className={styles.retryBtn}
          onClick={() => {
            void albumsQuery.refetch()
          }}
        >
          重试
        </button>
      </div>
    )
  }

  const albums = albumsQuery.data ?? []
  if (albums.length === 0) {
    return (
      <EmptyState
        title="还没有专辑"
        description="扫描媒体库后，会按元数据汇总专辑。"
        hint="melo library scan <path>"
      />
    )
  }

  return (
    <ul
      className={styles.entityList}
      aria-label="专辑列表"
      data-testid="albums-list"
    >
      {albums.map((album) => (
        <li key={album.id} className={styles.entityItem}>
          <p className={styles.entityName}>{album.title}</p>
          <p className={styles.entityMeta}>
            {album.year != null ? album.year : '未知年份'}
          </p>
        </li>
      ))}
    </ul>
  )
}
