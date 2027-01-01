import { Command } from 'cmdk'
import {
  BarChart3,
  Compass,
  Disc3,
  Download,
  Globe,
  Heart,
  ListMusic,
  Lock,
  Palette,
  Puzzle,
  Sparkles,
  Speaker,
  Unlock,
} from 'lucide-react'
import { isTauriDesktop } from '../api/client'
import { useDesktopOfflineStore } from '../desktop/offlineStore'
import { useLyricsOverlayControl } from '../features/player/desktopLyricsControl'
import {
  type OutputTarget,
  usePlayerStore,
} from '../features/player/playerStore'
import {
  MOTION_MODE_OPTIONS,
  SKIN_PRESETS,
  useSkinStore,
} from '../features/theme/skinStore'
import { ModalShell } from './MotionPrimitives'

export type NavSection =
  | 'library'
  | 'favorites'
  | 'albums'
  | 'playlists'
  | 'stats'
  | 'discover'
  | 'downloads'
  | 'plugins'
  | 'audio'

interface CommandPaletteProps {
  open: boolean
  onClose: () => void
  onNavigate: (section: NavSection) => void
  onToggleExclusive: () => void
}

/**
 * 基于 `cmdk` 的全局 `⌘K / Ctrl+K` 命令面板：支持快速切视图、切皮肤、切出声通道与进入沉浸歌词页。
 *
 * # 参数
 * - `open`：是否打开命令面板
 * - `onClose`：关闭回调
 * - `onNavigate`：切换主视图回调
 * - `onToggleExclusive`：切换独占模式回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function CommandPalette({
  open,
  onClose,
  onNavigate,
  onToggleExclusive,
}: CommandPaletteProps) {
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const lyricsControl = useLyricsOverlayControl()
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const setOutputTarget = usePlayerStore((s) => s.setOutputTarget)
  const connectionMode = useDesktopOfflineStore((s) => s.connectionMode)
  const isDesktop = isTauriDesktop()
  const nextOutputTarget: OutputTarget = isDesktop
    ? outputTarget === 'desktop-native'
      ? 'browser'
      : outputTarget === 'browser' && connectionMode === 'remote'
        ? 'remote-daemon'
        : 'desktop-native'
    : outputTarget === 'browser'
      ? 'remote-daemon'
      : 'browser'
  const outputTargetLabel =
    outputTarget === 'desktop-native'
      ? '本机原生引擎'
      : outputTarget === 'browser'
        ? '浏览器音频'
        : '远端主机扬声器'
  const setSkin = useSkinStore((s) => s.setSkin)
  const motionMode = useSkinStore((s) => s.motionMode)
  const setMotionMode = useSkinStore((s) => s.setMotionMode)

  const runAndClose = (fn: () => void) => {
    onClose()
    fn()
  }

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      align="top"
      zIndexClassName="z-[65]"
      ariaLabel="全局命令面板"
      backdropAriaLabel="关闭命令面板遮罩"
      panelClassName="w-[520px] max-w-[92vw] overflow-hidden rounded-[14px] border"
    >
      <Command label="Melo 命令面板">
        <Command.Input
          autoFocus
          placeholder="输入命令：歌词、皮肤、独占模式、浏览器出声、插件…"
          className="w-full border-b bg-transparent px-4 py-3 text-sm outline-none"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        <Command.List className="max-h-80 overflow-y-auto p-1.5">
          <Command.Empty
            className="py-6 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            没有匹配的命令
          </Command.Empty>

          <Command.Group heading="导航与播放">
            <Command.Item
              onSelect={() => runAndClose(() => setImmersiveOpen(true))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Disc3 className="h-3.5 w-3.5" />
              <span>打开居中沉浸歌词播放页 (L)</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(lyricsControl.toggleOpen)}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <span className="inline-flex h-3.5 w-3.5 items-center justify-center text-[11px] font-semibold">
                词
              </span>
              <span>
                {lyricsControl.isDesktop
                  ? lyricsControl.isOpen
                    ? '关闭桌面悬浮歌词'
                    : '开启桌面悬浮歌词（独立透明穿透窗）'
                  : lyricsControl.isOpen
                    ? '关闭独立悬浮歌词'
                    : '开启独立悬浮歌词（支持拖拽与独立小窗）'}
              </span>
            </Command.Item>
            {lyricsControl.isDesktop && lyricsControl.isOpen && (
              <Command.Item
                onSelect={() => runAndClose(lyricsControl.toggleLocked)}
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                {lyricsControl.isLocked ? (
                  <Unlock className="h-3.5 w-3.5 text-amber-500" />
                ) : (
                  <Lock className="h-3.5 w-3.5" />
                )}
                <span>
                  {lyricsControl.isLocked
                    ? '解锁桌面歌词穿透（恢复拖拽）'
                    : '锁定桌面歌词穿透（Click-through）'}
                </span>
              </Command.Item>
            )}
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('library'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <ListMusic className="h-3.5 w-3.5" />
              <span>切换到全部歌曲</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('favorites'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Heart className="h-3.5 w-3.5 text-[#e5486d]" />
              <span>打开我喜欢的音乐</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('discover'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Compass className="h-3.5 w-3.5" />
              <span>打开发现页（插件排行榜与推荐歌单）</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('downloads'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Download className="h-3.5 w-3.5" />
              <span>打开下载收歌（YouTube / Bilibili 原轨与 MV）</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('stats'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <BarChart3 className="h-3.5 w-3.5" />
              <span>查看听歌足迹与统计</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('playlists'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <ListMusic className="h-3.5 w-3.5" />
              <span>打开我的歌单与文件夹歌单</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(() => onNavigate('plugins'))}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Puzzle className="h-3.5 w-3.5" />
              <span>前往插件中心</span>
            </Command.Item>
            <Command.Item
              onSelect={() =>
                runAndClose(() => setOutputTarget(nextOutputTarget))
              }
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Globe className="h-3.5 w-3.5" />
              <span>切换出声方式（当前：{outputTargetLabel}）</span>
            </Command.Item>
            <Command.Item
              onSelect={() => runAndClose(onToggleExclusive)}
              className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
            >
              <Speaker className="h-3.5 w-3.5" />
              <span>切换独占 / Bit-Perfect 输出模式</span>
            </Command.Item>
          </Command.Group>

          <Command.Group heading="换肤与动效">
            {SKIN_PRESETS.map((skin) => (
              <Command.Item
                key={skin.id}
                onSelect={() => runAndClose(() => setSkin(skin.id))}
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                <Palette className="h-3.5 w-3.5" />
                <span>切换皮肤：{skin.name}</span>
              </Command.Item>
            ))}
            {MOTION_MODE_OPTIONS.map((option) => (
              <Command.Item
                key={option.id}
                onSelect={() => runAndClose(() => setMotionMode(option.id))}
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>
                  界面动效：{option.name}
                  {motionMode === option.id ? '（当前）' : ''}
                </span>
              </Command.Item>
            ))}
          </Command.Group>
        </Command.List>
      </Command>
    </ModalShell>
  )
}
