import { Command } from 'cmdk'
import {
  BarChart3,
  Disc3,
  Globe,
  Heart,
  ListMusic,
  Palette,
  Puzzle,
  Speaker,
} from 'lucide-react'
import { usePlayerStore } from '../features/player/playerStore'
import { SKIN_PRESETS, useSkinStore } from '../features/theme/skinStore'
import { useAnimatedPresence } from './MotionPrimitives'

export type NavSection =
  | 'library'
  | 'favorites'
  | 'albums'
  | 'playlists'
  | 'stats'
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
  const floatingLyricsOpen = usePlayerStore((s) => s.floatingLyricsOpen)
  const setFloatingLyricsOpen = usePlayerStore((s) => s.setFloatingLyricsOpen)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const setOutputTarget = usePlayerStore((s) => s.setOutputTarget)
  const setSkin = useSkinStore((s) => s.setSkin)
  const { mounted, visible } = useAnimatedPresence(open, 200)

  if (!mounted) return null

  const state = visible ? 'open' : 'closed'
  const runAndClose = (fn: () => void) => {
    onClose()
    fn()
  }

  return (
    <div className="fixed inset-0 z-[65] flex items-start justify-center pt-[12vh]">
      <button
        type="button"
        onClick={onClose}
        aria-label="关闭命令面板遮罩"
        data-state={state}
        className="melo-backdrop fixed inset-0 bg-black/35 backdrop-blur-xs"
      />
      <div
        data-state={state}
        className="melo-modal relative z-10 w-[520px] max-w-[92vw] overflow-hidden rounded-[14px] border"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-strong)',
          boxShadow: 'var(--shadow-overlay)',
        }}
        role="dialog"
        aria-label="全局命令面板"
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
                onSelect={() =>
                  runAndClose(() => setFloatingLyricsOpen(!floatingLyricsOpen))
                }
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                <span className="inline-flex h-3.5 w-3.5 items-center justify-center text-[11px] font-semibold">
                  词
                </span>
                <span>
                  {floatingLyricsOpen
                    ? '关闭独立悬浮歌词'
                    : '开启独立悬浮歌词（支持拖拽与独立小窗）'}
                </span>
              </Command.Item>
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
                  runAndClose(() =>
                    setOutputTarget(
                      outputTarget === 'browser' ? 'daemon' : 'browser',
                    ),
                  )
                }
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                <Globe className="h-3.5 w-3.5" />
                <span>
                  切换出声方式（当前：
                  {outputTarget === 'browser' ? '浏览器前端' : 'Daemon 纯 Rust'}
                  ）
                </span>
              </Command.Item>
              <Command.Item
                onSelect={() => runAndClose(onToggleExclusive)}
                className="flex cursor-pointer items-center gap-2 rounded-md px-3 py-2 text-xs aria-selected:bg-[var(--bg-hover)]"
              >
                <Speaker className="h-3.5 w-3.5" />
                <span>切换独占 / Bit-Perfect 输出模式</span>
              </Command.Item>
            </Command.Group>

            <Command.Group heading="换肤中心">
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
            </Command.Group>
          </Command.List>
        </Command>
      </div>
    </div>
  )
}
