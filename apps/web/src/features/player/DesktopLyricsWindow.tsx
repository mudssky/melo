import { useEffect, useState } from 'react'
import {
  type DesktopLyricsSyncEvent,
  emitDesktopMediaAction,
  setDesktopLyricsLocked,
  setDesktopLyricsOpen,
  subscribeDesktopLyricsLock,
  subscribeDesktopLyricsSync,
} from '../../desktop/bridge'
import {
  type FloatingLyricsFontSize,
  FloatingLyricsSurface,
  stepFloatingFontSize,
} from './FloatingLyricsSurface'
import { ensureCustomLyricsFontLoaded } from './lyricsFontLoader'

/**
 * 独立透明穿透桌面悬浮歌词窗口入口（挂载于 `/?window=desktop-lyrics`）：
 * - 按需创建、关闭即销毁，零额外主应用状态开销；
 * - 直接复用与 Web 端共享的 `<FloatingLyricsSurface hostMode="desktop" />`；
 * - 支持鼠标穿透锁定（Click-through）与系统托盘/主窗口双入口同步解锁。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DesktopLyricsWindow() {
  const [payload, setPayload] = useState<DesktopLyricsSyncEvent>({
    title: 'Melo 桌面歌词',
    artist: null,
    primary_line: '等待播放…',
    secondary_line: '可在托盘菜单或主窗口锁定/解锁穿透',
    synced: false,
    is_playing: false,
    lyrics_font_family: null,
    lyrics_font_id: null,
    lyrics_font_weight: null,
  })
  const [locked, setLocked] = useState(false)
  const [twoLine, setTwoLine] = useState(true)
  const [fontSize, setFontSize] = useState<FloatingLyricsFontSize>('md')

  useEffect(() => {
    document.documentElement.style.background = 'transparent'
    document.body.style.background = 'transparent'

    let disposed = false
    const cleanups: Array<() => void> = []

    void (async () => {
      const unlistenSync = await subscribeDesktopLyricsSync((next) => {
        if (!disposed) setPayload(next)
      })
      if (disposed) unlistenSync()
      else cleanups.push(unlistenSync)

      const unlistenLock = await subscribeDesktopLyricsLock((nextLocked) => {
        if (!disposed) setLocked(nextLocked)
      })
      if (disposed) unlistenLock()
      else cleanups.push(unlistenLock)
    })()

    return () => {
      disposed = true
      for (const fn of cleanups) fn()
    }
  }, [])

  // 独立桌面歌词窗口收到自定义字体 ID 时，同步载入该窗口自身的 document.fonts
  useEffect(() => {
    if (payload.lyrics_font_id == null || !payload.lyrics_font_family) return
    void ensureCustomLyricsFontLoaded(
      payload.lyrics_font_id,
      payload.lyrics_font_family,
      document,
    )
  }, [payload.lyrics_font_id, payload.lyrics_font_family])

  return (
    <div
      data-tauri-drag-region={!locked ? true : undefined}
      className="flex h-screen w-screen items-center justify-center bg-transparent p-1.5 select-none"
    >
      <div
        data-tauri-drag-region={!locked ? true : undefined}
        className="w-full"
      >
        <FloatingLyricsSurface
          hostMode="desktop"
          title={payload.title}
          artist={payload.artist}
          isPlaying={payload.is_playing}
          lyrics={{
            primary: payload.primary_line,
            secondary: payload.secondary_line ?? null,
            synced: payload.synced,
          }}
          fontSize={fontSize}
          lyricsFontFamily={payload.lyrics_font_family ?? null}
          lyricsFontWeight={payload.lyrics_font_weight ?? 500}
          twoLine={twoLine}
          locked={locked}
          onPrev={() => void emitDesktopMediaAction('previous')}
          onTogglePlay={() => void emitDesktopMediaAction('play_pause')}
          onNext={() => void emitDesktopMediaAction('next')}
          onStepFontSize={(delta) =>
            setFontSize((prev) => stepFloatingFontSize(prev, delta))
          }
          onToggleTwoLine={() => setTwoLine((prev) => !prev)}
          onToggleLocked={() => {
            const next = !locked
            setLocked(next)
            void setDesktopLyricsLocked(next)
          }}
          onClose={() => void setDesktopLyricsOpen(false)}
        />
      </div>
    </div>
  )
}
