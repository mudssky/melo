import { Library, ListMusic, Settings } from 'lucide-react'
import type { ReactNode } from 'react'
import { NavLink } from 'react-router-dom'

import { getStoredApiToken } from '@/api/client'
import { useHealth } from '@/api/useHealth'
import { AuthBanner } from '@/components/AuthBanner'
import { useLibraryPlaylistRealtime } from '@/features/library/libraryRealtime'
import { TaskProgressBanner } from '@/features/library/TaskProgressBanner'
import { PlayerBar } from '@/features/player'

import styles from './AppShell.module.css'

/**
 * 顶部栏：Logo、连接状态占位。
 *
 * @returns TopBar 节点
 */
function TopBar() {
  const health = useHealth()
  const online = health.isSuccess && health.data.status.length > 0

  const hasToken = getStoredApiToken() != null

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
        <span
          className={styles.authHint}
          data-testid="auth-token-status"
          data-configured={hasToken ? 'true' : 'false'}
        >
          {hasToken ? '已配置 token' : '未配置 token'}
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

type AppShellProps = {
  /** 主内容区（通常是路由出口）。 */
  children: ReactNode
}

/**
 * 应用壳：TopBar / Sidebar / Main / PlayerBar。
 *
 * @param props 组件属性
 * @param props.children 主内容区
 * @returns 应用壳布局
 */
export function AppShell({ children }: AppShellProps) {
  // 全局订阅 library / playlists 变更，防抖失效 React Query
  useLibraryPlaylistRealtime()

  return (
    <div className={styles.shell} data-testid="app-shell">
      <TopBar />
      <Sidebar />
      <div className={styles.mainColumn}>
        <AuthBanner />
        <TaskProgressBanner />
        <main className={styles.main}>{children}</main>
      </div>
      <PlayerBar />
    </div>
  )
}
