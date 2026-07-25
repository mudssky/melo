import styles from './AppShell.module.css'

/**
 * 歌单占位页。
 *
 * @returns 页面节点
 */
export function PlaylistsPage() {
  return (
    <section className={styles.page}>
      <h1 className={styles.pageTitle}>Playlists</h1>
      <p className={styles.pageHint}>歌单页面占位，后续接入 playlist API。</p>
    </section>
  )
}

/**
 * 设置占位页。
 *
 * @returns 页面节点
 */
export function SettingsPage() {
  return (
    <section className={styles.page}>
      <h1 className={styles.pageTitle}>Settings</h1>
      <p className={styles.pageHint}>设置页面占位，连接与主题配置后续接入。</p>
    </section>
  )
}

// Library 业务页已迁至 features/library；保留 re-export 以防旧引用。
export {
  AlbumsPage,
  ArtistsPage,
  LibraryLayout as LibraryPage,
  SearchPage,
  SongsPage,
} from '@/features/library'
