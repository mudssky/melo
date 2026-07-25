import styles from './AppShell.module.css'

/**
 * 音乐库占位页。
 *
 * @returns 页面节点
 */
export function LibraryPage() {
  return (
    <section className={styles.page}>
      <h1 className={styles.pageTitle}>Library</h1>
      <p className={styles.pageHint}>
        音乐库页面占位，业务列表在后续任务接入。
      </p>
    </section>
  )
}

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

export { SettingsPage } from '@/features/settings'
