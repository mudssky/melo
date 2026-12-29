import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Disc,
  ListMusic,
  Music2,
  Palette,
  Puzzle,
  Search,
  Speaker,
} from 'lucide-react'
import { useCallback, useEffect, useState } from 'react'
import { createApiClient, unwrapApiData } from './api/client'
import { CommandPalette, type NavSection } from './components/CommandPalette'
import { AuthGate } from './features/auth/AuthGate'
import {
  AlbumsView,
  PlaylistsView,
} from './features/library/AlbumsAndPlaylistsView'
import { LibraryView } from './features/library/LibraryView'
import { TagEditorDrawer } from './features/library/TagEditorDrawer'
import { AudioPlaybackBridge } from './features/player/AudioPlaybackBridge'
import { ImmersivePlayer } from './features/player/ImmersivePlayer'
import { PlayerBar } from './features/player/PlayerBar'
import { PlaylistDrawer } from './features/player/PlaylistDrawer'
import { usePlayerStore } from './features/player/playerStore'
import { PluginsView } from './features/plugins/PluginsView'
import { AudioSettingsView } from './features/settings/AudioSettingsView'
import { SkinCenterPopover } from './features/theme/SkinCenterPopover'
import { useSkinStore } from './features/theme/skinStore'

const VIEW_TITLES: Record<NavSection, string> = {
  library: '全部歌曲',
  albums: '专辑墙',
  playlists: '我的歌单',
  plugins: '插件发现与一键入库',
  audio: '音频引擎与设置',
}

/**
 * Melo v2 应用根壳体：
 * - 固定 `100dvh` 高密度工作台（左侧导航 + 顶栏换肤/信号胶囊 + 受控滚动主视图 + 底部播放栏）
 * - 支持键盘全局快捷键（`⌘K`/`Ctrl+K` 命令面板、`Space` 播停、`L` 切沉浸歌词、`Esc` 关闭弹层）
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
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const setPlaylistDrawerOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)

  const [section, setSection] = useState<NavSection>('library')
  const [skinOpen, setSkinOpen] = useState(false)
  const [cmdOpen, setCmdOpen] = useState(false)
  const [editingSongId, setEditingSongId] = useState<number | null>(null)
  const [toast, setToast] = useState<string | null>(null)

  const notify = useCallback((msg: string) => {
    setToast(msg)
  }, [])

  useEffect(() => {
    hydrateSkin()
  }, [hydrateSkin])

  useEffect(() => {
    if (!toast) return
    const timer = window.setTimeout(() => setToast(null), 2600)
    return () => window.clearTimeout(timer)
  }, [toast])

  // 全局快捷键绑定
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') {
        e.preventDefault()
        setCmdOpen((prev) => !prev)
        return
      }
      if (e.key === 'Escape') {
        setCmdOpen(false)
        setSkinOpen(false)
        setEditingSongId(null)
        setImmersiveOpen(false)
        setPlaylistDrawerOpen(false)
        return
      }
      const tag = (document.activeElement?.tagName ?? '').toUpperCase()
      if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return
      if (e.key === ' ') {
        e.preventDefault()
        togglePlay()
      } else if (e.key.toLowerCase() === 'l') {
        setImmersiveOpen(true)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [togglePlay, setImmersiveOpen, setPlaylistDrawerOpen])

  const { data: stats } = useQuery({
    queryKey: ['library-stats'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/stats')
      return unwrapApiData(resp)
    },
  })

  const { data: audioStatus } = useQuery({
    queryKey: ['audio-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/audio/status')
      return unwrapApiData(resp)
    },
  })

  const toggleExclusiveMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/audio/config', {
        body: { exclusive_mode: !(audioStatus?.exclusive_mode ?? false) },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (next) => {
      void queryClient.invalidateQueries({ queryKey: ['audio-status'] })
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

  return (
    <AuthGate onAuthenticated={() => notify('✓ 已解锁 Melo 会话')}>
      <div className="flex h-dvh w-screen flex-col overflow-hidden">
        <AudioPlaybackBridge />

        <div className="flex min-h-0 flex-1 overflow-hidden">
          {/* Sidebar */}
          <aside
            className="hidden w-[224px] shrink-0 flex-col gap-4 border-r px-2.5 py-3.5 md:flex"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center justify-between px-2 pb-1">
              <div className="flex items-center gap-2">
                <span className="flex h-6 w-6 items-center justify-center rounded-md bg-[#1a1c20] text-xs font-bold text-[#e0a85c]">
                  M
                </span>
                <span className="text-sm font-semibold">Melo</span>
              </div>
              <span
                className="font-mono-num rounded border px-1.5 py-0.5 text-[10px]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                v2.0
              </span>
            </div>

            <nav className="space-y-4">
              <div>
                <div
                  className="px-2.5 pb-1 text-[11px] font-medium"
                  style={{ color: 'var(--text-muted)' }}
                >
                  本地曲库
                </div>
                <div className="space-y-0.5">
                  <NavButton
                    active={section === 'library'}
                    icon={<Music2 className="h-4 w-4" />}
                    label="全部歌曲"
                    badge={stats ? String(stats.songs) : undefined}
                    onClick={() => setSection('library')}
                  />
                  <NavButton
                    active={section === 'albums'}
                    icon={<Disc className="h-4 w-4" />}
                    label="专辑墙"
                    badge={stats ? String(stats.albums) : undefined}
                    onClick={() => setSection('albums')}
                  />
                  <NavButton
                    active={section === 'playlists'}
                    icon={<ListMusic className="h-4 w-4" />}
                    label="我的歌单"
                    onClick={() => setSection('playlists')}
                  />
                </div>
              </div>

              <div>
                <div
                  className="px-2.5 pb-1 text-[11px] font-medium"
                  style={{ color: 'var(--text-muted)' }}
                >
                  扩展与引擎
                </div>
                <div className="space-y-0.5">
                  <NavButton
                    active={section === 'plugins'}
                    icon={<Puzzle className="h-4 w-4" />}
                    label="插件发现与入库"
                    badge="JS"
                    onClick={() => setSection('plugins')}
                  />
                  <NavButton
                    active={section === 'audio'}
                    icon={<Speaker className="h-4 w-4" />}
                    label="音频引擎与设置"
                    badge={audioStatus?.exclusive_mode ? 'EXC' : 'SHR'}
                    onClick={() => setSection('audio')}
                  />
                </div>
              </div>
            </nav>

            <div
              className="mt-auto space-y-1.5 rounded-[10px] border p-2.5 text-[11px]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <div className="flex items-center justify-between">
                <span>出声通道</span>
                <span className="font-mono-num">
                  {outputTarget === 'browser' ? 'Browser' : 'Daemon'}
                </span>
              </div>
              <div className="flex items-center justify-between">
                <span>内嵌标签真源</span>
                <span className="font-mono-num">lofty 0.26</span>
              </div>
            </div>
          </aside>

          {/* Right Main Area */}
          <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
            {/* TopBar */}
            <header
              className="flex h-[52px] shrink-0 items-center justify-between gap-3 border-b px-4"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <h1 className="truncate text-[15px] font-semibold">
                {VIEW_TITLES[section]}
              </h1>

              <button
                type="button"
                onClick={() => setCmdOpen(true)}
                className="hidden h-8 w-72 items-center justify-between rounded-md border px-2.5 text-xs transition hover:border-[var(--border-strong)] sm:flex"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                <span className="flex items-center gap-1.5">
                  <Search className="h-3.5 w-3.5" />
                  <span>命令面板：切皮肤、切独占、搜功能…</span>
                </span>
                <kbd
                  className="font-mono-num rounded border px-1.5 py-0.5 text-[10px]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  ⌘K
                </kbd>
              </button>

              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setSection('audio')}
                  className="font-mono-num hidden items-center gap-1.5 rounded-full border px-2.5 py-1 text-[11px] sm:inline-flex"
                  style={{
                    background: audioStatus?.exclusive_mode
                      ? 'var(--signal-exclusive-soft)'
                      : 'var(--bg-elevated)',
                    borderColor: audioStatus?.exclusive_mode
                      ? 'rgba(15, 138, 100, 0.36)'
                      : 'var(--border-subtle)',
                    color: audioStatus?.exclusive_mode
                      ? 'var(--signal-exclusive)'
                      : 'var(--text-secondary)',
                  }}
                >
                  <span>
                    {outputTarget === 'browser'
                      ? 'Web Audio'
                      : audioStatus?.exclusive_mode
                        ? 'Exclusive · Bit-Perfect'
                        : 'Shared · Resampled'}
                  </span>
                </button>

                <button
                  type="button"
                  onClick={() => setSkinOpen((prev) => !prev)}
                  className="inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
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
              </div>
            </header>

            {/* Active View */}
            {section === 'library' && (
              <LibraryView
                onEditTags={(id) => {
                  setPlaylistDrawerOpen(false)
                  setEditingSongId(id)
                }}
                onNotify={notify}
              />
            )}
            {section === 'albums' && <AlbumsView />}
            {section === 'playlists' && <PlaylistsView onNotify={notify} />}
            {section === 'plugins' && <PluginsView onNotify={notify} />}
            {section === 'audio' && <AudioSettingsView onNotify={notify} />}
          </div>
        </div>

        {/* Bottom Fixed Player Bar */}
        <PlayerBar />

        {/* Overlays & Drawers */}
        <SkinCenterPopover open={skinOpen} onClose={() => setSkinOpen(false)} />
        <PlaylistDrawer />
        <TagEditorDrawer
          songId={editingSongId}
          onClose={() => setEditingSongId(null)}
          onNotify={notify}
        />
        <ImmersivePlayer
          audioStatus={audioStatus}
          onEditTags={(id) => setEditingSongId(id)}
          onToggleExclusive={() => toggleExclusiveMutation.mutate()}
        />
        <CommandPalette
          open={cmdOpen}
          onClose={() => setCmdOpen(false)}
          onNavigate={setSection}
          onToggleExclusive={() => toggleExclusiveMutation.mutate()}
        />

        {toast && (
          <div
            className="fixed bottom-24 left-1/2 z-50 -translate-x-1/2 rounded-full px-4 py-2 text-xs shadow-lg"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
            role="status"
          >
            {toast}
          </div>
        )}
      </div>
    </AuthGate>
  )
}

interface NavButtonProps {
  active: boolean
  icon: React.ReactNode
  label: string
  badge?: string
  onClick: () => void
}

function NavButton({ active, icon, label, badge, onClick }: NavButtonProps) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center justify-between rounded-md px-2.5 py-1.5 text-left text-[13px] transition hover:bg-[var(--bg-hover)]"
      style={{
        background: active ? 'var(--accent-soft)' : undefined,
        color: active ? 'var(--accent-primary)' : 'var(--text-secondary)',
        fontWeight: active ? 600 : 400,
      }}
    >
      <span className="flex min-w-0 items-center gap-2">
        {icon}
        <span className="truncate">{label}</span>
      </span>
      {badge && (
        <span
          className="font-mono-num text-[11px]"
          style={{ color: 'var(--text-muted)' }}
        >
          {badge}
        </span>
      )}
    </button>
  )
}
