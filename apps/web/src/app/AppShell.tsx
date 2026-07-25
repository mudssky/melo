import { Library, ListMusic, Settings } from 'lucide-react'
import type { ReactNode } from 'react'
import { NavLink } from 'react-router-dom'

import { useHealth } from '@/api/useHealth'

import styles from './AppShell.module.css'

/**
 * 顶部栏：Logo、连接状态占位。
 *
 * @returns TopBar 节点
 */
function TopBar() {
  const health = useHealth()
  const online = health.isSuccess && health.data.status.length > 0

  return (
    <header className={styles.topbar}>
      <div className={styles.brand}>
        <span className={styles.brandMark} aria-hidden />
        <span>Melo</span>
      </div>
      <div className={styles.topbarMeta}>
        <span
          className={online ? styles.statusOnline : styles.statusOffline}
          data-testid="connection-status"
        >
          {health.isLoading
            ? '连接中…'
            : online
              ? `在线 · ${health.data.instance_id}`
              : '未连接 daemon'}
        </span>
      </div>
    </header>
  )
}

/**
 * 侧栏导航占位。
 *
 * @returns Sidebar 节点
 */
function Sidebar() {
  return (
    <nav className={styles.sidebar} aria-label="主导航">
      <NavLink
        to="/library"
        className={({ isActive }) =>
          isActive
            ? `${styles.navLink} ${styles.navLinkActive}`
            : styles.navLink
        }
      >
        <Library size={18} aria-hidden />
        Library
      </NavLink>
      <NavLink
        to="/playlists"
        className={({ isActive }) =>
          isActive
            ? `${styles.navLink} ${styles.navLinkActive}`
            : styles.navLink
        }
      >
        <ListMusic size={18} aria-hidden />
        Playlists
      </NavLink>
      <NavLink
        to="/settings"
        className={({ isActive }) =>
          isActive
            ? `${styles.navLink} ${styles.navLinkActive}`
            : styles.navLink
        }
      >
        <Settings size={18} aria-hidden />
        Settings
      </NavLink>
    </nav>
  )
}

/**
 * 底部播放器壳占位（高度 80px），不实现真实播放逻辑。
 *
 * @returns PlayerBar 占位节点
 */
function PlayerBarPlaceholder() {
  return (
    <footer className={styles.playerBar} data-testid="player-bar-placeholder">
      <span className={styles.playerPlaceholder}>
        PlayerBar 占位 · 高度 80px · 后续任务实现
      </span>
    </footer>
  )
}

type AppShellProps = {
  /** 主内容区（通常是路由出口）。 */
  children: ReactNode
}

/**
 * 应用壳：TopBar / Sidebar / Main / PlayerBar 占位布局。
 *
 * @param props 组件属性
 * @param props.children 主内容区
 * @returns 应用壳布局
 */
export function AppShell({ children }: AppShellProps) {
  return (
    <div className={styles.shell} data-testid="app-shell">
      <TopBar />
      <Sidebar />
      <main className={styles.main}>{children}</main>
      <PlayerBarPlaceholder />
    </div>
  )
}
