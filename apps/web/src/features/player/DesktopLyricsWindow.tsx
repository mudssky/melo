import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  attachDesktopDragRegion,
  type DesktopLyricsSyncEvent,
  emitDesktopMediaAction,
  getDesktopWindowState,
  setDesktopLyricsLocked,
  setDesktopLyricsOpen,
  subscribeDesktopLyricsLock,
  subscribeDesktopLyricsState,
  subscribeDesktopLyricsSync,
} from '../../desktop/bridge'
import {
  buildRichLineFromDesktopPayload,
  computeInterpolatedLyricTime,
} from './desktopLyricsControl'
import {
  type FloatingLyricsFontSize,
  FloatingLyricsSurface,
  stepFloatingFontSize,
} from './FloatingLyricsSurface'
import { ensureCustomLyricsFontLoaded } from './lyricsFontLoader'

const DESKTOP_LYRICS_PREF_KEY = 'melo.v2.desktopLyrics.pref'
const LOCK_HINT_DURATION_MS = 2800

interface DesktopLyricsDisplayPrefs {
  twoLine: boolean
  fontSize: FloatingLyricsFontSize
}

function readInitialDesktopLyricsPrefs(): DesktopLyricsDisplayPrefs {
  if (typeof window === 'undefined') {
    return { twoLine: true, fontSize: 'md' }
  }
  try {
    const raw = window.localStorage.getItem(DESKTOP_LYRICS_PREF_KEY)
    if (!raw) return { twoLine: true, fontSize: 'md' }
    const parsed = JSON.parse(raw) as Partial<DesktopLyricsDisplayPrefs>
    return {
      twoLine: typeof parsed.twoLine === 'boolean' ? parsed.twoLine : true,
      fontSize:
        parsed.fontSize === 'sm' ||
        parsed.fontSize === 'md' ||
        parsed.fontSize === 'lg'
          ? parsed.fontSize
          : 'md',
    }
  } catch {
    return { twoLine: true, fontSize: 'md' }
  }
}

function writeDesktopLyricsPrefs(prefs: DesktopLyricsDisplayPrefs): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(DESKTOP_LYRICS_PREF_KEY, JSON.stringify(prefs))
  } catch {
    // 忽略受限存储异常
  }
}

const DEFAULT_PAYLOAD: DesktopLyricsSyncEvent = {
  title: 'Melo 桌面歌词',
  artist: null,
  primary_line: '等待播放…',
  secondary_line: '可在托盘菜单或主窗口锁定/解锁穿透',
  synced: false,
  is_playing: false,
  lyrics_font_family: null,
  lyrics_font_id: null,
  lyrics_font_weight: null,
  position_seconds: 0,
  line_start_seconds: null,
  line_end_seconds: null,
  translated_line: null,
  words: [],
}

/**
 * 独立透明穿透桌面悬浮歌词窗口入口（挂载于 `/?window=desktop-lyrics`）：
 * - 按需创建、关闭即销毁，零额外主应用状态开销；
 * - 基于主窗口锚点时间戳在本地驱动 60fps `requestAnimationFrame` 插值，实现顺滑逐字卡拉 OK 扫色与译文显示；
 * - 持久化 `twoLine` / `fontSize` 样式偏好，并在进入穿透锁定时展示短暂无打扰解锁指引。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DesktopLyricsWindow() {
  const [payload, setPayload] =
    useState<DesktopLyricsSyncEvent>(DEFAULT_PAYLOAD)
  const [locked, setLocked] = useState(false)
  const [showLockHint, setShowLockHint] = useState(false)
  const [prefs, setPrefs] = useState<DesktopLyricsDisplayPrefs>(
    readInitialDesktopLyricsPrefs,
  )
  const [liveTimeSeconds, setLiveTimeSeconds] = useState(0)

  const clockAnchorRef = useRef({
    positionSeconds: 0,
    timestampMs: typeof performance !== 'undefined' ? performance.now() : 0,
  })
  const prevLockedRef = useRef(false)
  const lockHintTimerRef = useRef<number | null>(null)
  const dragRootRef = useRef<HTMLDivElement | null>(null)

  useEffect(
    () =>
      attachDesktopDragRegion(dragRootRef.current, {
        enabled: !locked,
      }),
    [locked],
  )

  const updatePrefs = useCallback(
    (
      updater: (prev: DesktopLyricsDisplayPrefs) => DesktopLyricsDisplayPrefs,
    ) => {
      setPrefs((prev) => {
        const next = updater(prev)
        writeDesktopLyricsPrefs(next)
        return next
      })
    },
    [],
  )

  const applyLockedState = useCallback((nextLocked: boolean) => {
    setLocked(nextLocked)
    if (!prevLockedRef.current && nextLocked) {
      setShowLockHint(true)
      if (lockHintTimerRef.current != null) {
        window.clearTimeout(lockHintTimerRef.current)
      }
      lockHintTimerRef.current = window.setTimeout(() => {
        setShowLockHint(false)
        lockHintTimerRef.current = null
      }, LOCK_HINT_DURATION_MS)
    } else if (!nextLocked) {
      setShowLockHint(false)
      if (lockHintTimerRef.current != null) {
        window.clearTimeout(lockHintTimerRef.current)
        lockHintTimerRef.current = null
      }
    }
    prevLockedRef.current = nextLocked
  }, [])

  useEffect(() => {
    document.documentElement.dataset.transparentWindow = 'true'
    document.documentElement.style.background = 'transparent'
    document.body.style.background = 'transparent'
    const rootEl = document.getElementById('root')
    if (rootEl) {
      rootEl.style.background = 'transparent'
    }

    let disposed = false
    const cleanups: Array<() => void> = []

    void (async () => {
      const initialWinState = await getDesktopWindowState()
      if (!disposed && initialWinState) {
        prevLockedRef.current = initialWinState.desktop_lyrics_locked
        setLocked(initialWinState.desktop_lyrics_locked)
      }

      const unlistenSync = await subscribeDesktopLyricsSync((next) => {
        if (disposed) return
        const pos = Math.max(0, next.position_seconds ?? 0)
        clockAnchorRef.current = {
          positionSeconds: pos,
          timestampMs: performance.now(),
        }
        setLiveTimeSeconds(pos)
        setPayload(next)
      })
      if (disposed) unlistenSync()
      else cleanups.push(unlistenSync)

      const unlistenState = await subscribeDesktopLyricsState((state) => {
        if (!disposed) applyLockedState(state.locked)
      })
      if (disposed) unlistenState()
      else cleanups.push(unlistenState)

      const unlistenLock = await subscribeDesktopLyricsLock((nextLocked) => {
        if (!disposed) applyLockedState(nextLocked)
      })
      if (disposed) unlistenLock()
      else cleanups.push(unlistenLock)
    })()

    return () => {
      disposed = true
      delete document.documentElement.dataset.transparentWindow
      if (lockHintTimerRef.current != null) {
        window.clearTimeout(lockHintTimerRef.current)
      }
      for (const fn of cleanups) fn()
    }
  }, [applyLockedState])

  // 播放中且存在同步逐字时间轴时，本地驱动 60fps 时钟插值以实现顺滑逐字扫色
  const hasKaraokeWords =
    payload.synced && Array.isArray(payload.words) && payload.words.length > 0
  useEffect(() => {
    if (
      !payload.is_playing ||
      !hasKaraokeWords ||
      typeof window === 'undefined'
    ) {
      return
    }
    let rafId = 0
    const tick = () => {
      const anchor = clockAnchorRef.current
      const nextTime = computeInterpolatedLyricTime({
        anchorPositionSeconds: anchor.positionSeconds,
        anchorTimestampMs: anchor.timestampMs,
        nowTimestampMs: performance.now(),
        isPlaying: true,
        lineEndSeconds: payload.line_end_seconds,
      })
      setLiveTimeSeconds(nextTime)
      rafId = window.requestAnimationFrame(tick)
    }
    rafId = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [payload.is_playing, hasKaraokeWords, payload.line_end_seconds])

  // 独立桌面歌词窗口收到自定义字体 ID 时，同步载入该窗口自身的 document.fonts
  useEffect(() => {
    if (payload.lyrics_font_id == null || !payload.lyrics_font_family) return
    void ensureCustomLyricsFontLoaded(
      payload.lyrics_font_id,
      payload.lyrics_font_family,
      document,
    )
  }, [payload.lyrics_font_id, payload.lyrics_font_family])

  const activeRichLine = useMemo(
    () => buildRichLineFromDesktopPayload(payload),
    [payload],
  )

  return (
    <div
      ref={dragRootRef}
      data-tauri-drag-region={!locked ? true : undefined}
      className="relative flex h-screen w-screen items-center justify-center bg-transparent p-1.5 select-none"
    >
      <div
        data-tauri-drag-region={!locked ? true : undefined}
        className="h-full w-full"
      >
        <FloatingLyricsSurface
          hostMode="desktop"
          title={payload.title}
          artist={payload.artist}
          isPlaying={payload.is_playing}
          lyrics={{
            primary: payload.primary_line,
            secondary: payload.secondary_line ?? null,
            translation: payload.translated_line ?? null,
            synced: payload.synced,
          }}
          activeRichLine={activeRichLine}
          liveTimeSeconds={liveTimeSeconds}
          fontSize={prefs.fontSize}
          lyricsFontFamily={payload.lyrics_font_family ?? null}
          lyricsFontWeight={payload.lyrics_font_weight ?? 500}
          twoLine={prefs.twoLine}
          locked={locked}
          onPrev={() => void emitDesktopMediaAction('previous')}
          onTogglePlay={() => void emitDesktopMediaAction('play_pause')}
          onNext={() => void emitDesktopMediaAction('next')}
          onStepFontSize={(delta) =>
            updatePrefs((prev) => ({
              ...prev,
              fontSize: stepFloatingFontSize(prev.fontSize, delta),
            }))
          }
          onToggleTwoLine={() =>
            updatePrefs((prev) => ({ ...prev, twoLine: !prev.twoLine }))
          }
          onToggleLocked={() => {
            const next = !locked
            applyLockedState(next)
            void setDesktopLyricsLocked(next)
          }}
          onClose={() => void setDesktopLyricsOpen(false)}
        />
      </div>

      {showLockHint && (
        <div
          role="status"
          className="pointer-events-none fixed top-2 left-1/2 z-50 -translate-x-1/2 whitespace-nowrap rounded-full border border-white/15 bg-[#12141a]/88 px-3 py-1 text-[11px] font-medium text-amber-200 shadow-lg"
        >
          已锁定穿透 · 可从主窗口或托盘菜单解锁
        </div>
      )}
    </div>
  )
}
