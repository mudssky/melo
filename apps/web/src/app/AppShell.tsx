import { Library, ListMusic, Menu, Settings, X } from 'lucide-react'
import {
  type ReactNode,
  useCallback,
  useEffect,
  useId,
  useRef,
  useState,
} from 'react'
import { NavLink } from 'react-router-dom'

import { getStoredApiToken } from '@/api/client'
import { useHealth } from '@/api/useHealth'
import { AuthBanner } from '@/components/AuthBanner'
import { useLibraryPlaylistRealtime } from '@/features/library/libraryRealtime'
import { TaskProgressBanner } from '@/features/library/TaskProgressBanner'
import { PlayerBar } from '@/features/player'

import styles from './AppShell.module.css'

type NavItemsProps = {
  /** 导航项点击（移动抽屉内用于关闭）。 */
  onNavigate?: () => void
}

/**
 * 主导航链接列表。
 *
 * @param props.onNavigate 可选点击回调
 * @returns nav 节点
 */
function NavItems({ onNavigate }: NavItemsProps) {
  return (
    <>
      <NavLink
        to="/library"
        className={({ isActive }) =>
          isActive
            ? `${styles.navLink} ${styles.navLinkActive}`
            : styles.navLink
        }
        onClick={onNavigate}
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
        onClick={onNavigate}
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
        onClick={onNavigate}
      >
        <Settings size={18} aria-hidden />
        Settings
      </NavLink>
    </>
  )
}

type TopBarProps = {
  /** 移动端菜单是否打开。 */
  menuOpen: boolean
  /** 切换移动端菜单。 */
  onToggleMenu: () => void
  /** 与抽屉关联的 id。 */
  menuId: string
}

/**
 * 顶部栏：汉堡（移动）+ Logo + 连接状态。
 *
 * @param props 菜单状态
 * @returns TopBar 节点
 */
function TopBar({ menuOpen, onToggleMenu, menuId }: TopBarProps) {
  const health = useHealth()
  const online = health.isSuccess && health.data.status.length > 0
  const hasToken = getStoredApiToken() != null

  return (
    <header className={styles.topbar}>
      <div className={styles.topbarStart}>
        <button
          type="button"
          className={styles.menuButton}
          aria-label={menuOpen ? '关闭导航菜单' : '打开导航菜单'}
          aria-expanded={menuOpen}
          aria-controls={menuId}
          data-testid="nav-menu-button"
          onClick={onToggleMenu}
        >
          {menuOpen ? (
            <X size={20} aria-hidden />
          ) : (
            <Menu size={20} aria-hidden />
          )}
        </button>
        <div className={styles.brand}>
          <span className={styles.brandMark} aria-hidden />
          <span>Melo</span>
        </div>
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
 * 桌面侧栏导航。
 *
 * @returns Sidebar 节点
 */
function Sidebar() {
  return (
    <nav
      className={styles.sidebar}
      aria-label="主导航"
      data-testid="desktop-sidebar"
    >
      <NavItems />
    </nav>
  )
}

type MobileNavDrawerProps = {
  /** 是否打开。 */
  open: boolean
  /** 关闭。 */
  onClose: () => void
  /** 抽屉 id。 */
  menuId: string
}

/**
 * 移动端导航抽屉（简单 focus：打开时聚焦关闭区，Escape 关闭）。
 *
 * @param props 开关状态
 * @returns 抽屉节点
 */
function MobileNavDrawer({ open, onClose, menuId }: MobileNavDrawerProps) {
  const panelRef = useRef<HTMLElement | null>(null)

  useEffect(() => {
    if (!open) {
      return
    }
    panelRef.current?.querySelector<HTMLElement>('a,button')?.focus()
    /**
     * Escape 关闭抽屉。
     *
     * @param event 键盘事件
     */
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        onClose()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
    }
  }, [open, onClose])

  if (!open) {
    return null
  }

  return (
    <div className={styles.drawerRoot} data-testid="mobile-nav-drawer">
      <button
        type="button"
        className={styles.drawerBackdrop}
        aria-label="关闭导航菜单"
        data-testid="nav-drawer-backdrop"
        onClick={onClose}
      />
      <nav
        ref={panelRef}
        id={menuId}
        className={styles.drawerPanel}
        aria-label="主导航"
        data-testid="mobile-nav-panel"
      >
        <div className={styles.drawerHeader}>
          <span className={styles.drawerTitle}>导航</span>
          <button
            type="button"
            className={styles.drawerClose}
            aria-label="关闭"
            data-testid="nav-drawer-close"
            onClick={onClose}
          >
            <X size={18} aria-hidden />
          </button>
        </div>
        <NavItems onNavigate={onClose} />
      </nav>
    </div>
  )
}

type AppShellProps = {
  /** 主内容区（通常是路由出口）。 */
  children: ReactNode
}

/**
 * 应用壳：TopBar / Sidebar（桌面）或抽屉（移动）/ Main / PlayerBar。
 *
 * @param props 组件属性
 * @param props.children 主内容区
 * @returns 应用壳布局
 */
export function AppShell({ children }: AppShellProps) {
  useLibraryPlaylistRealtime()
  const [menuOpen, setMenuOpen] = useState(false)
  const menuId = useId()

  const closeMenu = useCallback(() => {
    setMenuOpen(false)
  }, [])

  const toggleMenu = useCallback(() => {
    setMenuOpen((prev) => !prev)
  }, [])

  return (
    <div className={styles.shell} data-testid="app-shell">
      <TopBar menuOpen={menuOpen} onToggleMenu={toggleMenu} menuId={menuId} />
      <Sidebar />
      <MobileNavDrawer open={menuOpen} onClose={closeMenu} menuId={menuId} />
      <div className={styles.mainColumn}>
        <AuthBanner />
        <TaskProgressBanner />
        <main className={styles.main}>{children}</main>
      </div>
      <PlayerBar />
    </div>
  )
}
