import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  BarChart3,
  ChevronRight,
  Compass,
  Disc,
  Download,
  Folder,
  Heart,
  ListMusic,
  Lock,
  Menu,
  Minimize2,
  Minus,
  Music2,
  Palette,
  PanelLeftClose,
  PanelLeftOpen,
  Puzzle,
  Search,
  Settings,
  Sparkles,
  Square,
  Subtitles,
  Unlock,
  X,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import {
  lazy,
  Suspense,
  startTransition,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import { createApiClient, isTauriDesktop, unwrapApiData } from './api/client'
import { BrandMark } from './components/BrandMark'
import type { NavSection } from './components/CommandPalette'
import {
  CollapsibleSection,
  MOTION_DURATION,
  MOTION_EASE,
  MotionTabIndicator,
  PopoverShell,
} from './components/MotionPrimitives'
import {
  attachDesktopDragRegion,
  closeDesktopWindow,
  enterDesktopMiniMode,
  isMacDesktop,
  minimizeDesktopWindow,
  setDesktopNativeExclusive,
  toggleMaximizeDesktopWindow,
} from './desktop/bridge'
import { useDesktopOfflineStore } from './desktop/offlineStore'
import { AuthGate } from './features/auth/AuthGate'
import {
  buildUnifiedPlaylists,
  PlaylistsView,
} from './features/library/AlbumsAndPlaylistsView'
import { LibraryView } from './features/library/LibraryView'
import type { PlaylistTarget } from './features/library/PlaylistDetailView'
import type { TagEditTarget } from './features/library/TagEditorDrawer'
import { AudioPlaybackBridge } from './features/player/AudioPlaybackBridge'
import {
  type AudioPopoverAnchor,
  AudioStatusPopover,
} from './features/player/AudioStatusPopover'
import { useLyricsOverlayControl } from './features/player/desktopLyricsControl'
import { ensureCustomLyricsFontLoaded } from './features/player/lyricsFontLoader'
import { PlayerBar } from './features/player/PlayerBar'
import { PlaylistDrawer } from './features/player/PlaylistDrawer'
import { usePlayerSkinStore } from './features/player/playerSkinStore'
import { usePlayerStore } from './features/player/playerStore'
import { useScrapePreviewStore } from './features/player/scrapePreviewStore'
import type { SongFootprintTarget } from './features/stats/SongFootprintDrawer'
import { SkinCenterPopover } from './features/theme/SkinCenterPopover'
import { useSkinStore } from './features/theme/skinStore'
import { useHasMounted } from './lib/useContainerInnerWidth'

// 首屏非必需的低频视图、抽屉、歌词动效引擎与桌面专属桥接按需懒加载，显著减小主入口 JS 体积
const CommandPalette = lazy(() =>
  import('./components/CommandPalette').then((m) => ({
    default: m.CommandPalette,
  })),
)
const DesktopRuntimeBridge = lazy(() =>
  import('./desktop/DesktopRuntimeBridge').then((m) => ({
    default: m.DesktopRuntimeBridge,
  })),
)
const AlbumsView = lazy(() =>
  import('./features/library/AlbumsView').then((m) => ({
    default: m.AlbumsView,
  })),
)
const TagEditorDrawer = lazy(() =>
  import('./features/library/TagEditorDrawer').then((m) => ({
    default: m.TagEditorDrawer,
  })),
)
const DirectTrackScrapeModal = lazy(() =>
  import('./features/library/TrackScrapeModal').then((m) => ({
    default: m.DirectTrackScrapeModal,
  })),
)
const FloatingLyrics = lazy(() =>
  import('./features/player/FloatingLyrics').then((m) => ({
    default: m.FloatingLyrics,
  })),
)
const ImmersivePlayer = lazy(() =>
  import('./features/player/ImmersivePlayer').then((m) => ({
    default: m.ImmersivePlayer,
  })),
)
const MiniPlayer = lazy(() =>
  import('./features/player/MiniPlayer').then((m) => ({
    default: m.MiniPlayer,
  })),
)
const PluginsView = lazy(() =>
  import('./features/plugins/PluginsView').then((m) => ({
    default: m.PluginsView,
  })),
)
const DiscoverView = lazy(() =>
  import('./features/plugins/DiscoverView').then((m) => ({
    default: m.DiscoverView,
  })),
)
const DownloadView = lazy(() =>
  import('./features/downloads/DownloadView').then((m) => ({
    default: m.DownloadView,
  })),
)
const AudioSettingsView = lazy(() =>
  import('./features/settings/AudioSettingsView').then((m) => ({
    default: m.AudioSettingsView,
  })),
)
const ListeningStatsView = lazy(() =>
  import('./features/stats/ListeningStatsView').then((m) => ({
    default: m.ListeningStatsView,
  })),
)
const SongFootprintDrawer = lazy(() =>
  import('./features/stats/SongFootprintDrawer').then((m) => ({
    default: m.SongFootprintDrawer,
  })),
)

const SIDEBAR_COLLAPSED_KEY = 'melo.v2.sidebarCollapsed'
const SIDEBAR_PLAYLISTS_OPEN_KEY = 'melo.v2.sidebarPlaylistsOpen'
const ACTIVE_SECTION_KEY = 'melo.v2.activeSection'

const VIEW_TITLES: Record<NavSection, string> = {
  library: '全部歌曲',
  favorites: '我喜欢的音乐',
  albums: '专辑墙',
  playlists: '我的歌单',
  stats: '听歌足迹',
  discover: '发现',
  downloads: '下载收歌',
  plugins: '插件',
  audio: '设置',
}

function readInitialSection(): NavSection {
  if (typeof window === 'undefined') return 'library'
  const saved = window.localStorage.getItem(ACTIVE_SECTION_KEY)
  if (
    saved === 'library' ||
    saved === 'favorites' ||
    saved === 'albums' ||
    saved === 'playlists' ||
    saved === 'stats' ||
    saved === 'discover' ||
    saved === 'downloads' ||
    saved === 'plugins' ||
    saved === 'audio'
  ) {
    return saved
  }
  return 'library'
}

function readInitialSidebarCollapsed(): boolean {
  if (typeof window === 'undefined') return false
  return window.localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1'
}

function readInitialSidebarPlaylistsOpen(): boolean {
  if (typeof window === 'undefined') return true
  return window.localStorage.getItem(SIDEBAR_PLAYLISTS_OPEN_KEY) !== '0'
}

function isSamePlaylistTarget(
  a: PlaylistTarget | null,
  b: PlaylistTarget,
): boolean {
  if (!a || a.type !== b.type) return false
  if (a.type === 'stored' && b.type === 'stored') return a.name === b.name
  if (a.type === 'folder' && b.type === 'folder') {
    return a.rootId === b.rootId && a.relativeDir === b.relativeDir
  }
  return false
}

/**
 * Melo v2 应用根壳体：
 * - 固定 `100dvh` 高密度工作台（可折叠左侧导航 + 侧栏直达歌单列表 + 顶栏换肤/音频状态浮层 + 受控滚动主视图 + 底部播放栏）
 * - 支持键盘全局快捷键（`⌘K`/`Ctrl+K` 命令面板、`Space` 播停、`L` 切沉浸歌词、`Esc` 分层逐级关闭弹层）
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`
 */
export function App() {
  const queryClient = useQueryClient()
  const hydrateSkin = useSkinStore((s) => s.hydrate)
  const syncPlayerSkinFromServer = usePlayerSkinStore((s) => s.syncFromServer)
  const lyricsFontFamily = usePlayerSkinStore((s) => s.lyricsFontFamily)
  const lyricsFontId = usePlayerSkinStore((s) => s.lyricsFontId)
  const immersiveOpen = usePlayerStore((s) => s.immersiveOpen)
  const floatingLyricsOpen = usePlayerStore((s) => s.floatingLyricsOpen)
  const playlistDrawerOpen = usePlayerStore((s) => s.playlistDrawerOpen)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const setPlaylistDrawerOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)
  const offlineMode = useDesktopOfflineStore((s) => s.offlineMode)
  const connectionDiagnostic = useDesktopOfflineStore(
    (s) => s.connectionDiagnostic,
  )
  const activeProfileName = useDesktopOfflineStore((s) => s.activeProfileName)
  const pendingOfflineEvents = useDesktopOfflineStore(
    (s) => s.pendingPlayEventsCount,
  )
  const availableUpdate = useDesktopOfflineStore((s) => s.availableUpdate)
  const miniMode = useDesktopOfflineStore((s) => s.miniMode)
  const setMiniModeState = useDesktopOfflineStore((s) => s.setMiniModeState)
  const lyricsControl = useLyricsOverlayControl()
  const isDesktop = isTauriDesktop()
  const isMac = isMacDesktop()
  const isCustomChromeDesktop = isDesktop && !isMac
  const topbarDragRef = useRef<HTMLElement | null>(null)
  const macSidebarDragRef = useRef<HTMLDivElement | null>(null)

  useEffect(() => {
    if (!isDesktop || miniMode) return
    const unbindTop = attachDesktopDragRegion(topbarDragRef.current, {
      enabled: true,
      doubleClickMaximize: true,
    })
    const unbindSide = isMac
      ? attachDesktopDragRegion(macSidebarDragRef.current, {
          enabled: true,
          doubleClickMaximize: true,
        })
      : () => {}
    return () => {
      unbindTop()
      unbindSide()
    }
  }, [isDesktop, isMac, miniMode])

  // 进入单 WebView 迷你胶囊模式时清空画布背景，退出时恢复常规主窗画布
  useEffect(() => {
    if (miniMode) {
      document.documentElement.dataset.transparentWindow = 'true'
    } else {
      delete document.documentElement.dataset.transparentWindow
    }
    return () => {
      delete document.documentElement.dataset.transparentWindow
    }
  }, [miniMode])

  const [section, setSection] = useState<NavSection>(readInitialSection)
  const [activePlaylist, setActivePlaylist] = useState<PlaylistTarget | null>(
    null,
  )
  const [activeAlbumId, setActiveAlbumId] = useState<number | null>(null)
  const [sidebarCollapsed, setSidebarCollapsed] = useState<boolean>(
    readInitialSidebarCollapsed,
  )
  const [sidebarPlaylistsOpen, setSidebarPlaylistsOpen] = useState<boolean>(
    readInitialSidebarPlaylistsOpen,
  )
  const [mobileNavOpen, setMobileNavOpen] = useState(false)
  const [skinOpen, setSkinOpen] = useState(false)
  const [audioPopoverOpen, setAudioPopoverOpen] = useState(false)
  const [audioPopoverAnchor, setAudioPopoverAnchor] =
    useState<AudioPopoverAnchor | null>(null)

  const toggleAudioPopover = useCallback((anchor?: AudioPopoverAnchor) => {
    setSkinOpen(false)
    setMobileNavOpen(false)
    setAudioPopoverOpen((prev) => {
      const next = !prev
      if (next && anchor) {
        setAudioPopoverAnchor(anchor)
      }
      return next
    })
  }, [])
  const [cmdOpen, setCmdOpen] = useState(false)
  const [editingSong, setEditingSong] = useState<TagEditTarget | null>(null)
  const [scrapingSong, setScrapingSong] = useState<TagEditTarget | null>(null)
  const [inspectingSong, setInspectingSong] =
    useState<SongFootprintTarget | null>(null)
  // 延迟挂载但首次打开后保持常驻，兼顾首屏减重与抽屉/沉浸页退场动效完整性；桌面端永不挂载 Web 页内悬浮歌词
  const hasMountedImmersive = useHasMounted(immersiveOpen)
  const hasMountedFloatingLyrics = useHasMounted(
    !isTauriDesktop() && floatingLyricsOpen,
  )
  const hasMountedCmd = useHasMounted(cmdOpen)
  const hasMountedTagEditor = useHasMounted(editingSong != null)
  const hasMountedDirectScrape = useHasMounted(scrapingSong != null)
  const hasMountedFootprint = useHasMounted(inspectingSong != null)
  const [toast, setToast] = useState<string | null>(null)

  const notify = useCallback((msg: string) => {
    setToast(msg)
  }, [])

  const toggleSidebarCollapsed = useCallback(() => {
    setSidebarCollapsed((prev) => {
      const next = !prev
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(SIDEBAR_COLLAPSED_KEY, next ? '1' : '0')
      }
      return next
    })
  }, [])

  const toggleSidebarPlaylistsOpen = useCallback(() => {
    setSidebarPlaylistsOpen((prev) => {
      const next = !prev
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(
          SIDEBAR_PLAYLISTS_OPEN_KEY,
          next ? '1' : '0',
        )
      }
      return next
    })
  }, [])

  const navigateSection = useCallback((next: NavSection) => {
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ACTIVE_SECTION_KEY, next)
    }
    startTransition(() => {
      setSection(next)
      if (next === 'playlists') {
        setActivePlaylist(null)
      }
      if (next === 'albums') {
        setActiveAlbumId(null)
      }
    })
  }, [])

  const openPlaylistDirect = useCallback((target: PlaylistTarget) => {
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(ACTIVE_SECTION_KEY, 'playlists')
    }
    startTransition(() => {
      setSection('playlists')
      setActivePlaylist(target)
    })
  }, [])

  useEffect(() => {
    hydrateSkin()
    void syncPlayerSkinFromServer()
  }, [hydrateSkin, syncPlayerSkinFromServer])

  // 选中服务端自定义字体时，在主文档后台通过鉴权 fetch 加载并注册到 document.fonts
  useEffect(() => {
    if (lyricsFontId == null || !lyricsFontFamily) return
    void ensureCustomLyricsFontLoaded(lyricsFontId, lyricsFontFamily, document)
  }, [lyricsFontId, lyricsFontFamily])

  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => setToast(null), 2600)
    return () => window.clearTimeout(timer)
  }, [toast])

  // 全局快捷键绑定（Esc 分层逐级关闭；支持 Space 播停、L 沉浸页、M 静音、←/→ 进退 5s、Shift+←/→ 切歌、↑/↓ 调音量）
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setCmdOpen((prev) => !prev)
        return
      }
      if (e.key === 'Escape') {
        if (e.defaultPrevented) return
        if (cmdOpen) {
          setCmdOpen(false)
        } else if (audioPopoverOpen || skinOpen || mobileNavOpen) {
          setAudioPopoverOpen(false)
          setSkinOpen(false)
          setMobileNavOpen(false)
        } else if (useScrapePreviewStore.getState().active) {
          useScrapePreviewStore.getState().returnToModal()
        } else if (scrapingSong != null) {
          setScrapingSong(null)
        } else if (editingSong != null) {
          setEditingSong(null)
        } else if (inspectingSong != null) {
          setInspectingSong(null)
        } else if (playlistDrawerOpen) {
          setPlaylistDrawerOpen(false)
        } else if (immersiveOpen) {
          setImmersiveOpen(false)
        }
        return
      }
      if (e.defaultPrevented || e.metaKey || e.ctrlKey || e.altKey) return
      const activeEl = document.activeElement as HTMLElement | null
      const tag = (activeEl?.tagName ?? '').toUpperCase()
      if (
        tag === 'INPUT' ||
        tag === 'TEXTAREA' ||
        tag === 'SELECT' ||
        activeEl?.isContentEditable
      ) {
        return
      }
      if (e.key === ' ') {
        e.preventDefault()
        togglePlay()
      } else if (e.key.toLowerCase() === 'l') {
        setImmersiveOpen(!immersiveOpen)
      } else if (e.key.toLowerCase() === 'm') {
        e.preventDefault()
        usePlayerStore.getState().toggleMute()
      } else if (
        !cmdOpen &&
        activeEl?.getAttribute('role') !== 'slider' &&
        (e.key === 'ArrowLeft' ||
          e.key === 'ArrowRight' ||
          e.key === 'ArrowUp' ||
          e.key === 'ArrowDown')
      ) {
        const state = usePlayerStore.getState()
        if (e.key === 'ArrowLeft') {
          if (state.tracks.length === 0) return
          e.preventDefault()
          if (e.shiftKey) {
            state.stepPrev()
          } else {
            state.seekTo(Math.max(0, state.positionSeconds - 5))
          }
        } else if (e.key === 'ArrowRight') {
          if (state.tracks.length === 0) return
          e.preventDefault()
          if (e.shiftKey) {
            state.stepNext(false)
          } else {
            const currentTrack = state.tracks[state.currentIndex]
            const maxDur =
              state.durationSeconds || currentTrack?.durationSeconds || 0
            const nextPos = state.positionSeconds + 5
            state.seekTo(maxDur > 0 ? Math.min(maxDur, nextPos) : nextPos)
          }
        } else if (e.key === 'ArrowUp') {
          e.preventDefault()
          state.setVolume(state.volume + 5)
        } else if (e.key === 'ArrowDown') {
          e.preventDefault()
          state.setVolume(state.volume - 5)
        }
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [
    cmdOpen,
    audioPopoverOpen,
    skinOpen,
    mobileNavOpen,
    scrapingSong,
    editingSong,
    inspectingSong,
    playlistDrawerOpen,
    immersiveOpen,
    togglePlay,
    setImmersiveOpen,
    setPlaylistDrawerOpen,
  ])

  const { data: stats } = useQuery({
    queryKey: ['library-stats'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/stats')
      return unwrapApiData(resp)
    },
  })

  const { data: sidebarStoredPlaylists = [] } = useQuery({
    queryKey: ['playlists'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists')
      return unwrapApiData(resp)
    },
  })

  const { data: sidebarFolders } = useQuery({
    queryKey: ['library-folders-overview', 'default'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/folders', {
        params: { query: { recursive: false } },
      })
      return unwrapApiData(resp)
    },
  })

  const sidebarPlaylists = useMemo(
    () =>
      buildUnifiedPlaylists(
        sidebarStoredPlaylists,
        sidebarFolders?.current_root_id ?? undefined,
        sidebarFolders?.subfolders ?? [],
        false,
      ),
    [sidebarStoredPlaylists, sidebarFolders],
  )

  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const nativeAudioStatus = usePlayerStore((s) => s.nativeAudioStatus)
  const setNativeAudioStatus = usePlayerStore((s) => s.setNativeAudioStatus)
  const useDesktopNativeAudio =
    isTauriDesktop() && outputTarget !== 'remote-daemon'

  const { data: serverAudioStatus } = useQuery({
    queryKey: ['audio-status'],
    enabled: !useDesktopNativeAudio,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/audio/status')
      return unwrapApiData(resp)
    },
  })

  const audioStatus = useDesktopNativeAudio
    ? (nativeAudioStatus ?? undefined)
    : serverAudioStatus

  const toggleExclusiveMutation = useMutation({
    mutationFn: async () => {
      const nextExclusive = !(audioStatus?.exclusive_mode ?? false)
      if (useDesktopNativeAudio) {
        const snap = await setDesktopNativeExclusive(nextExclusive)
        const resolved = snap?.audio_status ?? nativeAudioStatus
        if (resolved) setNativeAudioStatus(resolved)
        return resolved ?? { exclusive_mode: nextExclusive }
      }
      const api = createApiClient()
      const resp = await api.POST('/api/audio/config', {
        body: { exclusive_mode: nextExclusive },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (next) => {
      if (useDesktopNativeAudio) {
        void queryClient.invalidateQueries({
          queryKey: ['desktop-native-audio-status'],
        })
      } else {
        void queryClient.invalidateQueries({ queryKey: ['audio-status'] })
      }
      notify(
        next.exclusive_mode
          ? '✓ 已切换为独占直出模式'
          : '✓ 已切换为共享重采样模式',
      )
    },
    onError: (err) => {
      notify(`切换失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const topbarTitle = useMemo(() => {
    if (section === 'playlists' && activePlaylist) {
      if (activePlaylist.type === 'stored') {
        return `歌单 · ${activePlaylist.name}`
      }
      const leaf =
        activePlaylist.label ||
        activePlaylist.relativeDir.split('/').pop() ||
        '曲库'
      return `歌单 · ${leaf}`
    }
    return VIEW_TITLES[section]
  }, [section, activePlaylist])

  return (
    <>
      {isTauriDesktop() && (
        <Suspense fallback={null}>
          <DesktopRuntimeBridge
            onNotify={notify}
            onOpenSettings={() => setSection('audio')}
          />
        </Suspense>
      )}
      <AuthGate
        onAuthenticated={() => {
          notify('✓ 已解锁 Melo 会话')
          void syncPlayerSkinFromServer()
        }}
        onOpenSettings={() => setSection('audio')}
      >
        <div className="flex h-dvh w-screen flex-col overflow-hidden">
          <AudioPlaybackBridge />

          {miniMode ? (
            <Suspense fallback={null}>
              <MiniPlayer />
            </Suspense>
          ) : (
            <>
              {offlineMode && (
                <div
                  className="flex shrink-0 items-center justify-between gap-2 border-b px-4 py-1.5 text-[11px]"
                  style={{
                    background: 'rgba(245, 158, 11, 0.14)',
                    borderColor: 'rgba(245, 158, 11, 0.35)',
                    color: 'var(--text-primary)',
                  }}
                  role="status"
                >
                  <span className="truncate">
                    离线只读听歌模式 · 远端服务端
                    {activeProfileName ? `（${activeProfileName}）` : ''}
                    {connectionDiagnostic
                      ? `：${connectionDiagnostic.summary}`
                      : '暂不可达，写操作已暂停；本机缓存曲目仍可播放'}
                    {pendingOfflineEvents > 0
                      ? ` · 待补报听歌记录 ${pendingOfflineEvents} 条`
                      : ''}
                  </span>
                  {section !== 'audio' && (
                    <button
                      type="button"
                      onClick={() => setSection('audio')}
                      className="shrink-0 rounded border px-2 py-0.5 text-[10px] font-medium hover:bg-black/10"
                      style={{ borderColor: 'rgba(245, 158, 11, 0.5)' }}
                    >
                      查看诊断
                    </button>
                  )}
                </div>
              )}

              <div className="flex min-h-0 flex-1 overflow-hidden">
                {/* Sidebar（支持展开/图标收起平滑过渡 + 可折叠歌单直达区；macOS 一体化顶栏顶部预留红绿灯安全区） */}
                <aside
                  className={`hidden shrink-0 flex-col gap-3 border-r pb-3.5 transition-[width] duration-200 ease-out md:flex ${
                    isMac ? 'pt-0' : 'pt-3.5'
                  } ${sidebarCollapsed ? 'w-[64px] px-2' : 'w-[220px] px-2.5'}`}
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  {isMac && (
                    <div
                      ref={macSidebarDragRef}
                      data-tauri-drag-region
                      className="h-9 w-full shrink-0"
                    />
                  )}
                  <div
                    className={`flex shrink-0 items-center pb-1 ${
                      sidebarCollapsed
                        ? 'justify-center px-0'
                        : 'justify-between px-2'
                    }`}
                  >
                    <div className="flex items-center gap-2">
                      <BrandMark size={24} className="shrink-0" />
                      {!sidebarCollapsed && (
                        <span className="text-sm font-semibold">Melo</span>
                      )}
                    </div>
                    {!sidebarCollapsed && (
                      <span
                        className="font-mono-num rounded border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        v2.0
                      </span>
                    )}
                  </div>

                  <nav className="flex min-h-0 flex-1 flex-col gap-3 overflow-hidden">
                    <div className="shrink-0">
                      {!sidebarCollapsed && (
                        <div
                          className="px-2.5 pb-1 text-[11px] font-medium"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          曲库
                        </div>
                      )}
                      <div className="space-y-0.5">
                        <NavButton
                          active={section === 'library'}
                          collapsed={sidebarCollapsed}
                          icon={<Music2 className="h-4 w-4 shrink-0" />}
                          label="全部歌曲"
                          badge={stats ? String(stats.songs) : undefined}
                          onClick={() => navigateSection('library')}
                        />
                        <NavButton
                          active={section === 'favorites'}
                          collapsed={sidebarCollapsed}
                          icon={
                            <Heart
                              className="h-4 w-4 shrink-0"
                              style={{
                                color:
                                  section === 'favorites'
                                    ? '#e5486d'
                                    : undefined,
                              }}
                              fill={
                                section === 'favorites'
                                  ? 'currentColor'
                                  : 'none'
                              }
                            />
                          }
                          label="我喜欢的音乐"
                          badge={
                            stats ? String(stats.favorites ?? 0) : undefined
                          }
                          onClick={() => navigateSection('favorites')}
                        />
                        <NavButton
                          active={section === 'albums'}
                          collapsed={sidebarCollapsed}
                          icon={<Disc className="h-4 w-4 shrink-0" />}
                          label="专辑墙"
                          badge={stats ? String(stats.albums) : undefined}
                          onClick={() => navigateSection('albums')}
                        />
                        <NavButton
                          active={
                            section === 'playlists' && activePlaylist === null
                          }
                          collapsed={sidebarCollapsed}
                          icon={<ListMusic className="h-4 w-4 shrink-0" />}
                          label="我的歌单"
                          badge={
                            sidebarPlaylists.length > 0
                              ? String(sidebarPlaylists.length)
                              : undefined
                          }
                          onClick={() => navigateSection('playlists')}
                        />
                        <NavButton
                          active={section === 'stats'}
                          collapsed={sidebarCollapsed}
                          icon={<BarChart3 className="h-4 w-4 shrink-0" />}
                          label="听歌足迹"
                          onClick={() => navigateSection('stats')}
                        />
                      </div>
                    </div>

                    {/* 侧栏直达歌单列表（单列表合并自建/导入/智能/文件夹歌单，1 次点击直达全宽详情） */}
                    {!sidebarCollapsed && sidebarPlaylists.length > 0 && (
                      <div className="flex min-h-0 flex-1 flex-col overflow-hidden">
                        <button
                          type="button"
                          onClick={toggleSidebarPlaylistsOpen}
                          className="flex shrink-0 items-center justify-between px-2.5 pb-1 text-[11px] font-medium transition-colors hover:text-[var(--text-primary)]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          <span>歌单直达 ({sidebarPlaylists.length})</span>
                          <ChevronRight
                            className={`h-3 w-3 transition-transform duration-200 ${
                              sidebarPlaylistsOpen ? 'rotate-90' : ''
                            }`}
                          />
                        </button>
                        <CollapsibleSection
                          open={sidebarPlaylistsOpen}
                          className="min-h-0 flex-1"
                        >
                          <div className="max-h-full space-y-0.5 overflow-y-auto pr-0.5">
                            {sidebarPlaylists.map((pl) => {
                              const isActive =
                                section === 'playlists' &&
                                isSamePlaylistTarget(activePlaylist, pl.target)
                              return (
                                <button
                                  key={pl.key}
                                  type="button"
                                  onClick={() => openPlaylistDirect(pl.target)}
                                  title={`${pl.name} (${pl.count} 首)`}
                                  className="melo-pressable relative flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[12.5px] hover:bg-[var(--bg-hover)]"
                                  style={{
                                    color: isActive
                                      ? 'var(--accent-primary)'
                                      : 'var(--text-secondary)',
                                    fontWeight: isActive ? 600 : 400,
                                  }}
                                >
                                  {isActive && (
                                    <MotionTabIndicator
                                      layoutId="sidebar-nav-pill"
                                      className="rounded-md"
                                      style={{
                                        background: 'var(--accent-soft)',
                                      }}
                                    />
                                  )}
                                  <span className="relative z-10 flex min-w-0 items-center gap-2">
                                    {pl.kind === 'folder' ? (
                                      <Folder className="h-3.5 w-3.5 shrink-0 opacity-75" />
                                    ) : pl.kind === 'smart' ? (
                                      <Sparkles className="h-3.5 w-3.5 shrink-0 opacity-75" />
                                    ) : (
                                      <ListMusic className="h-3.5 w-3.5 shrink-0 opacity-75" />
                                    )}
                                    <span className="truncate">{pl.name}</span>
                                  </span>
                                  <span
                                    className="font-mono-num relative z-10 ml-1.5 shrink-0 text-[10.5px]"
                                    style={{ color: 'var(--text-muted)' }}
                                  >
                                    {pl.count}
                                  </span>
                                </button>
                              )
                            })}
                          </div>
                        </CollapsibleSection>
                      </div>
                    )}

                    <div className="shrink-0">
                      {!sidebarCollapsed && (
                        <div
                          className="px-2.5 pb-1 text-[11px] font-medium"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          扩展
                        </div>
                      )}
                      <div className="space-y-0.5">
                        <NavButton
                          active={section === 'discover'}
                          collapsed={sidebarCollapsed}
                          icon={<Compass className="h-4 w-4 shrink-0" />}
                          label="发现"
                          onClick={() => navigateSection('discover')}
                        />
                        <NavButton
                          active={section === 'downloads'}
                          collapsed={sidebarCollapsed}
                          icon={<Download className="h-4 w-4 shrink-0" />}
                          label="下载收歌"
                          onClick={() => navigateSection('downloads')}
                        />
                        <NavButton
                          active={section === 'plugins'}
                          collapsed={sidebarCollapsed}
                          icon={<Puzzle className="h-4 w-4 shrink-0" />}
                          label="插件"
                          onClick={() => navigateSection('plugins')}
                        />
                        <NavButton
                          active={section === 'audio'}
                          collapsed={sidebarCollapsed}
                          icon={<Settings className="h-4 w-4 shrink-0" />}
                          label="设置"
                          badge={
                            availableUpdate?.available &&
                            availableUpdate.version
                              ? '新版本'
                              : undefined
                          }
                          onClick={() => navigateSection('audio')}
                        />
                      </div>
                    </div>
                  </nav>

                  <div className="shrink-0">
                    <button
                      type="button"
                      onClick={toggleSidebarCollapsed}
                      title={sidebarCollapsed ? '展开侧栏' : '收起侧栏'}
                      aria-label={sidebarCollapsed ? '展开侧栏' : '收起侧栏'}
                      className={`melo-pressable flex w-full items-center rounded-md border py-1.5 text-xs hover:bg-[var(--bg-hover)] ${
                        sidebarCollapsed
                          ? 'justify-center px-0'
                          : 'justify-between px-2.5'
                      }`}
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      {sidebarCollapsed ? (
                        <PanelLeftOpen className="h-4 w-4" />
                      ) : (
                        <>
                          <span>收起侧栏</span>
                          <PanelLeftClose className="h-4 w-4" />
                        </>
                      )}
                    </button>
                  </div>
                </aside>

                {/* Right Main Area */}
                <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
                  {/* TopBar（桌面端兼作一体化自绘标题栏：空白区域可原生拖动、双击最大化/还原） */}
                  <header
                    ref={topbarDragRef}
                    data-tauri-drag-region={isDesktop ? true : undefined}
                    className={`flex h-[52px] shrink-0 select-none items-center justify-between gap-3 border-b pr-4 ${
                      isMac
                        ? sidebarCollapsed
                          ? 'pl-[76px] md:pl-7'
                          : 'pl-[76px] md:pl-4'
                        : 'pl-4'
                    }`}
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <div className="flex min-w-0 items-center gap-2">
                      <button
                        type="button"
                        onClick={() => {
                          setSkinOpen(false)
                          setAudioPopoverOpen(false)
                          setMobileNavOpen((prev) => !prev)
                        }}
                        aria-label="打开页面导航菜单"
                        aria-expanded={mobileNavOpen}
                        className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)] md:hidden"
                        style={{
                          borderColor: mobileNavOpen
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                          color: mobileNavOpen
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        <Menu className="h-4 w-4" />
                      </button>
                      <h1 className="truncate text-[15px] font-semibold">
                        {topbarTitle}
                      </h1>
                    </div>

                    <button
                      type="button"
                      onClick={() => setCmdOpen(true)}
                      className="melo-pressable hidden h-8 w-52 items-center justify-between rounded-md border px-2.5 text-xs hover:border-[var(--border-strong)] sm:flex lg:w-72"
                      style={{
                        background: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-muted)',
                      }}
                    >
                      <span className="flex min-w-0 items-center gap-1.5">
                        <Search className="h-3.5 w-3.5 shrink-0" />
                        <span className="truncate">
                          命令面板：切皮肤、搜功能…
                        </span>
                      </span>
                      <kbd
                        className="font-mono-num shrink-0 rounded border px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        ⌘K
                      </kbd>
                    </button>

                    <div className="flex shrink-0 items-center gap-2">
                      {isTauriDesktop() && (
                        <>
                          <button
                            type="button"
                            onClick={lyricsControl.toggleOpen}
                            title={
                              lyricsControl.isOpen
                                ? lyricsControl.isLocked
                                  ? '关闭桌面悬浮歌词（当前已锁定穿透）'
                                  : '关闭桌面悬浮歌词'
                                : '开启桌面悬浮歌词'
                            }
                            aria-label={
                              lyricsControl.isOpen
                                ? '关闭桌面悬浮歌词'
                                : '开启桌面悬浮歌词'
                            }
                            aria-pressed={lyricsControl.isOpen}
                            className="melo-pressable relative inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: lyricsControl.isOpen
                                ? 'var(--accent-primary)'
                                : 'var(--border-subtle)',
                              color: lyricsControl.isOpen
                                ? 'var(--accent-primary)'
                                : 'var(--text-secondary)',
                            }}
                          >
                            <Subtitles className="h-3.5 w-3.5" />
                            {lyricsControl.isOpen && lyricsControl.isLocked && (
                              <span
                                aria-hidden="true"
                                className="absolute -top-0.5 -right-0.5 h-2 w-2 rounded-full bg-amber-400"
                              />
                            )}
                          </button>
                          {lyricsControl.isOpen && (
                            <button
                              type="button"
                              onClick={lyricsControl.toggleLocked}
                              title={
                                lyricsControl.isLocked
                                  ? '解锁桌面歌词（恢复拖拽）'
                                  : '锁定桌面歌词（开启鼠标穿透）'
                              }
                              aria-label={
                                lyricsControl.isLocked
                                  ? '解锁桌面歌词'
                                  : '锁定桌面歌词'
                              }
                              aria-pressed={lyricsControl.isLocked}
                              className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
                              style={{
                                borderColor: lyricsControl.isLocked
                                  ? '#f59e0b'
                                  : 'var(--border-subtle)',
                                color: lyricsControl.isLocked
                                  ? '#f59e0b'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              {lyricsControl.isLocked ? (
                                <Unlock className="h-3.5 w-3.5" />
                              ) : (
                                <Lock className="h-3.5 w-3.5" />
                              )}
                            </button>
                          )}
                          <button
                            type="button"
                            onClick={() => {
                              setMiniModeState(true, false)
                              void enterDesktopMiniMode()
                            }}
                            title="切换悬浮迷你胶囊模式"
                            aria-label="切换迷你模式"
                            className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Minimize2 className="h-3.5 w-3.5" />
                          </button>
                        </>
                      )}
                      <button
                        type="button"
                        onClick={() => {
                          setAudioPopoverOpen(false)
                          setMobileNavOpen(false)
                          setSkinOpen((prev) => !prev)
                        }}
                        className="melo-pressable inline-flex h-8 shrink-0 items-center gap-1.5 whitespace-nowrap rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
                        style={{
                          borderColor: skinOpen
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                          color: skinOpen
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                        aria-label="打开换肤中心"
                      >
                        <Palette className="h-3.5 w-3.5" />
                        <span>换肤</span>
                      </button>
                      {isCustomChromeDesktop && (
                        <div
                          data-no-drag="true"
                          className="ml-1 flex shrink-0 items-center gap-0.5 border-l pl-2"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          <button
                            type="button"
                            onClick={() => void minimizeDesktopWindow()}
                            title="最小化窗口"
                            aria-label="最小化窗口"
                            className="melo-pressable inline-flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            <Minus className="h-3.5 w-3.5" />
                          </button>
                          <button
                            type="button"
                            onClick={() => void toggleMaximizeDesktopWindow()}
                            title="最大化 / 还原窗口"
                            aria-label="最大化或还原窗口"
                            className="melo-pressable inline-flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            <Square className="h-3 w-3" />
                          </button>
                          <button
                            type="button"
                            onClick={() => void closeDesktopWindow()}
                            title="关闭窗口"
                            aria-label="关闭窗口"
                            className="melo-pressable inline-flex h-7 w-7 items-center justify-center rounded-md hover:bg-red-500/15 hover:text-red-500"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            <X className="h-3.5 w-3.5" />
                          </button>
                        </div>
                      )}
                    </div>
                  </header>

                  {/* Active View */}
                  <div
                    key={
                      section === 'playlists' && activePlaylist
                        ? `pl:${activePlaylist.type === 'stored' ? activePlaylist.name : activePlaylist.relativeDir}`
                        : section
                    }
                    className="melo-view-enter flex min-h-0 flex-1 flex-col overflow-hidden"
                  >
                    <Suspense fallback={<ViewLoadingFallback />}>
                      {section === 'library' && (
                        <LibraryView
                          preset="all"
                          onEditTags={(target) => {
                            setPlaylistDrawerOpen(false)
                            setEditingSong(target)
                          }}
                          onInspectSong={(target) => {
                            setPlaylistDrawerOpen(false)
                            setInspectingSong(target)
                          }}
                          onNotify={notify}
                        />
                      )}
                      {section === 'favorites' && (
                        <LibraryView
                          preset="favorites"
                          onEditTags={(target) => {
                            setPlaylistDrawerOpen(false)
                            setEditingSong(target)
                          }}
                          onInspectSong={(target) => {
                            setPlaylistDrawerOpen(false)
                            setInspectingSong(target)
                          }}
                          onNotify={notify}
                        />
                      )}
                      {section === 'albums' && (
                        <AlbumsView
                          selectedAlbumId={activeAlbumId}
                          onSelectAlbum={setActiveAlbumId}
                          onEditTags={(target) => {
                            setPlaylistDrawerOpen(false)
                            setEditingSong(target)
                          }}
                          onInspectSong={(target) => {
                            setPlaylistDrawerOpen(false)
                            setInspectingSong(target)
                          }}
                          onNotify={notify}
                        />
                      )}
                      {section === 'playlists' && (
                        <PlaylistsView
                          activeTarget={activePlaylist}
                          onSelectTarget={setActivePlaylist}
                          onEditTags={(target) => {
                            setPlaylistDrawerOpen(false)
                            setEditingSong(target)
                          }}
                          onInspectSong={(target) => {
                            setPlaylistDrawerOpen(false)
                            setInspectingSong(target)
                          }}
                          onNotify={notify}
                        />
                      )}
                      {section === 'stats' && (
                        <ListeningStatsView
                          onInspectSong={(target) => {
                            setPlaylistDrawerOpen(false)
                            setInspectingSong(target)
                          }}
                        />
                      )}
                      {section === 'discover' && (
                        <DiscoverView
                          onOpenPlugins={() => navigateSection('plugins')}
                          onNotify={notify}
                        />
                      )}
                      {section === 'downloads' && (
                        <DownloadView onNotify={notify} />
                      )}
                      {section === 'plugins' && (
                        <PluginsView onNotify={notify} />
                      )}
                      {section === 'audio' && (
                        <AudioSettingsView onNotify={notify} />
                      )}
                    </Suspense>
                  </div>
                </div>
              </div>

              {/* Bottom Fixed Player Bar */}
              <PlayerBar
                audioPopoverOpen={audioPopoverOpen}
                onToggleAudioPopover={toggleAudioPopover}
              />

              {/* Independent Floating Lyrics Overlay / Document PiP (Web 浏览器专用；桌面端由独立原生窗口完全接管) */}
              {!isTauriDesktop() && hasMountedFloatingLyrics && (
                <Suspense fallback={null}>
                  <FloatingLyrics onNotify={notify} />
                </Suspense>
              )}

              {/* Overlays & Drawers */}
              <PopoverShell
                open={mobileNavOpen}
                onClose={() => setMobileNavOpen(false)}
                ariaLabel="页面导航"
                origin="top-left"
                className="fixed top-14 left-4 w-56"
              >
                <div className="space-y-0.5">
                  {(
                    [
                      ['library', '全部歌曲', Music2],
                      ['favorites', '我喜欢的音乐', Heart],
                      ['albums', '专辑墙', Disc],
                      ['playlists', '我的歌单', ListMusic],
                      ['stats', '听歌足迹', BarChart3],
                      ['discover', '发现', Compass],
                      ['downloads', '下载收歌', Download],
                      ['plugins', '插件', Puzzle],
                      ['audio', '设置', Settings],
                    ] as const
                  ).map(([id, label, Icon]) => {
                    const active = section === id
                    return (
                      <button
                        key={id}
                        type="button"
                        onClick={() => {
                          navigateSection(id)
                          setMobileNavOpen(false)
                        }}
                        className="melo-pressable flex w-full items-center gap-2 rounded-md px-2.5 py-2 text-left text-xs hover:bg-[var(--bg-hover)]"
                        style={{
                          background: active ? 'var(--accent-soft)' : undefined,
                          color: active
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                          fontWeight: active ? 600 : 400,
                        }}
                      >
                        <Icon className="h-4 w-4 shrink-0" />
                        <span className="truncate">{label}</span>
                      </button>
                    )
                  })}
                </div>
              </PopoverShell>
              <AudioStatusPopover
                open={audioPopoverOpen}
                audioStatus={audioStatus}
                placement={immersiveOpen ? 'immersive' : 'bottom'}
                anchor={audioPopoverAnchor}
                onClose={() => setAudioPopoverOpen(false)}
                onToggleExclusive={() => toggleExclusiveMutation.mutate()}
                onOpenSettings={() => {
                  setImmersiveOpen(false)
                  navigateSection('audio')
                }}
                onNotify={notify}
              />
              <SkinCenterPopover
                open={skinOpen}
                onClose={() => setSkinOpen(false)}
              />
              {hasMountedImmersive && (
                <Suspense fallback={null}>
                  <ImmersivePlayer
                    audioStatus={audioStatus}
                    audioPopoverOpen={audioPopoverOpen}
                    onToggleAudioPopover={toggleAudioPopover}
                    onEditTags={(target) => setEditingSong(target)}
                    onScrapeTrack={(target) => setScrapingSong(target)}
                    onInspectSong={(target) => setInspectingSong(target)}
                  />
                </Suspense>
              )}
              <PlaylistDrawer />
              {hasMountedTagEditor && (
                <Suspense fallback={null}>
                  <TagEditorDrawer
                    target={editingSong}
                    onClose={() => setEditingSong(null)}
                    onNotify={notify}
                  />
                </Suspense>
              )}
              {hasMountedDirectScrape && (
                <Suspense fallback={null}>
                  <DirectTrackScrapeModal
                    target={scrapingSong}
                    onClose={() => setScrapingSong(null)}
                    onOpenTagEditor={(target) => {
                      setScrapingSong(null)
                      setEditingSong(target)
                    }}
                    onNotify={notify}
                  />
                </Suspense>
              )}
              {hasMountedFootprint && (
                <Suspense fallback={null}>
                  <SongFootprintDrawer
                    target={inspectingSong}
                    onClose={() => setInspectingSong(null)}
                  />
                </Suspense>
              )}
              {hasMountedCmd && (
                <Suspense fallback={null}>
                  <CommandPalette
                    open={cmdOpen}
                    onClose={() => setCmdOpen(false)}
                    onNavigate={navigateSection}
                    onToggleExclusive={() => toggleExclusiveMutation.mutate()}
                  />
                </Suspense>
              )}

              <AnimatePresence>
                {toast && (
                  <div
                    key="toast-host"
                    className="pointer-events-none fixed bottom-24 left-1/2 z-[70] -translate-x-1/2"
                  >
                    <m.div
                      key={toast}
                      initial={{ opacity: 0, y: 12, scale: 0.95 }}
                      animate={{ opacity: 1, y: 0, scale: 1 }}
                      exit={{ opacity: 0, y: 8, scale: 0.96 }}
                      transition={{
                        duration: MOTION_DURATION.base,
                        ease: MOTION_EASE,
                      }}
                      className="rounded-full px-4 py-2 text-xs shadow-lg"
                      style={{
                        background: 'var(--text-primary)',
                        color: 'var(--bg-surface)',
                      }}
                      role="status"
                    >
                      {toast}
                    </m.div>
                  </div>
                )}
              </AnimatePresence>
            </>
          )}
        </div>
      </AuthGate>
    </>
  )
}

function ViewLoadingFallback() {
  return (
    <div
      className="flex flex-1 items-center justify-center text-xs"
      style={{ color: 'var(--text-muted)' }}
    >
      正在加载视图…
    </div>
  )
}

interface NavButtonProps {
  active: boolean
  collapsed: boolean
  icon: React.ReactNode
  label: string
  badge?: string
  onClick: () => void
}

function NavButton({
  active,
  collapsed,
  icon,
  label,
  badge,
  onClick,
}: NavButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      title={collapsed ? (badge ? `${label} (${badge})` : label) : undefined}
      aria-label={label}
      className={`melo-pressable relative flex w-full items-center rounded-md py-1.5 text-left text-[13px] hover:bg-[var(--bg-hover)] ${
        collapsed ? 'justify-center px-0' : 'justify-between px-2.5'
      }`}
      style={{
        color: active ? 'var(--accent-primary)' : 'var(--text-secondary)',
        fontWeight: active ? 600 : 400,
      }}
    >
      {active && (
        <MotionTabIndicator
          layoutId="sidebar-nav-pill"
          className="rounded-md"
          style={{ background: 'var(--accent-soft)' }}
        />
      )}
      <span className="relative z-10 flex min-w-0 items-center gap-2">
        {icon}
        {!collapsed && <span className="truncate">{label}</span>}
      </span>
      {!collapsed && badge && (
        <span
          className="font-mono-num relative z-10 text-[11px]"
          style={{ color: 'var(--text-muted)' }}
        >
          {badge}
        </span>
      )}
    </button>
  )
}
