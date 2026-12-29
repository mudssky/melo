import { useQuery } from '@tanstack/react-query'
import type React from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { createApiClient, unwrapApiData } from '../../api/client'
import { parseRawLrc } from '../../lib/lyrics'
import {
  clampFloatingPosition,
  type FloatingLyricsFontSize,
  FloatingLyricsSurface,
  resolveFloatingLyricPair,
  stepFloatingFontSize,
} from './FloatingLyricsSurface'
import { usePlayerStore } from './playerStore'

const POS_STORAGE_KEY = 'melo.v2.floatingLyrics.pos'
const PREF_STORAGE_KEY = 'melo.v2.floatingLyrics.pref'

interface DocumentPictureInPictureApi {
  requestWindow: (options?: {
    width?: number
    height?: number
  }) => Promise<Window>
}

interface FloatingPrefs {
  fontSize: FloatingLyricsFontSize
  twoLine: boolean
  locked: boolean
}

function getDocumentPipApi(): DocumentPictureInPictureApi | null {
  if (typeof window === 'undefined') return null
  const api = (
    window as unknown as {
      documentPictureInPicture?: DocumentPictureInPictureApi
    }
  ).documentPictureInPicture
  return api && typeof api.requestWindow === 'function' ? api : null
}

function readInitialPrefs(): FloatingPrefs {
  if (typeof window === 'undefined') {
    return { fontSize: 'md', twoLine: true, locked: false }
  }
  try {
    const raw = window.localStorage.getItem(PREF_STORAGE_KEY)
    if (!raw) return { fontSize: 'md', twoLine: true, locked: false }
    const parsed = JSON.parse(raw) as Partial<FloatingPrefs>
    return {
      fontSize:
        parsed.fontSize === 'sm' ||
        parsed.fontSize === 'md' ||
        parsed.fontSize === 'lg'
          ? parsed.fontSize
          : 'md',
      twoLine: typeof parsed.twoLine === 'boolean' ? parsed.twoLine : true,
      locked: typeof parsed.locked === 'boolean' ? parsed.locked : false,
    }
  } catch {
    return { fontSize: 'md', twoLine: true, locked: false }
  }
}

function readInitialPosition(): { x: number; y: number } {
  if (typeof window === 'undefined') return { x: 24, y: 24 }
  const defaultPos = {
    x: Math.max(16, Math.round((window.innerWidth - 540) / 2)),
    y: Math.max(16, window.innerHeight - 196),
  }
  try {
    const raw = window.localStorage.getItem(POS_STORAGE_KEY)
    if (!raw) return defaultPos
    const parsed = JSON.parse(raw) as { x?: number; y?: number }
    if (typeof parsed.x === 'number' && typeof parsed.y === 'number') {
      return clampFloatingPosition(
        { x: parsed.x, y: parsed.y },
        { width: 540, height: 108 },
        { width: window.innerWidth, height: window.innerHeight },
      )
    }
  } catch {
    // 忽略异常缓存
  }
  return defaultPos
}

/**
 * 将主文档全部样式表复制到 Document Picture-in-Picture 独立窗口，确保 Tailwind 与换肤 CSS 变量完全生效。
 */
function copyStylesToPipWindow(pipWin: Window): void {
  pipWin.document.documentElement.className = document.documentElement.className
  pipWin.document.documentElement.dataset.skin =
    document.documentElement.dataset.skin ?? ''
  pipWin.document.title = 'Melo 悬浮歌词'
  pipWin.document.body.style.margin = '0'
  pipWin.document.body.style.height = '100vh'
  pipWin.document.body.style.overflow = 'hidden'
  pipWin.document.body.style.background = '#16181e'

  for (const sheet of Array.from(document.styleSheets)) {
    try {
      const cssRules = Array.from(sheet.cssRules)
        .map((rule) => rule.cssText)
        .join('\n')
      const style = pipWin.document.createElement('style')
      style.textContent = cssRules
      pipWin.document.head.appendChild(style)
    } catch {
      if (sheet.href) {
        const link = pipWin.document.createElement('link')
        link.rel = 'stylesheet'
        link.href = sheet.href
        pipWin.document.head.appendChild(link)
      }
    }
  }
}

interface FloatingLyricsProps {
  onNotify: (msg: string) => void
}

/**
 * Web 独立悬浮歌词宿主容器：
 * - 支持页内 60fps 自由拖拽、位置/字号/双行偏好记忆；
 * - 支持一键弹出浏览器原生 Document Picture-in-Picture 独立置顶小窗（切应用/最小化浏览器不消失）；
 * - 沉浸歌词页打开时自动隐藏页内悬浮条，避免重叠（已弹出的系统级 PiP 独立窗继续保留）。
 *
 * # 参数
 * - `onNotify`：轻量提示回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function FloatingLyrics({ onNotify }: FloatingLyricsProps) {
  const open = usePlayerStore((s) => s.floatingLyricsOpen)
  const setOpen = usePlayerStore((s) => s.setFloatingLyricsOpen)
  const immersiveOpen = usePlayerStore((s) => s.immersiveOpen)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const stepNext = usePlayerStore((s) => s.stepNext)

  const [prefs, setPrefs] = useState<FloatingPrefs>(readInitialPrefs)
  const [pos, setPos] = useState<{ x: number; y: number }>(readInitialPosition)
  const [pipWindow, setPipWindow] = useState<Window | null>(null)
  const containerRef = useRef<HTMLDivElement | null>(null)
  const dragRef = useRef<{
    pointerId: number
    offsetX: number
    offsetY: number
  } | null>(null)

  const current =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  const { data: lyricsData } = useQuery({
    queryKey: ['song-lyrics', current?.id],
    enabled: open && current != null,
    queryFn: async () => {
      if (!current) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}/lyrics', {
        params: { path: { id: current.id } },
      })
      return unwrapApiData(resp)
    },
  })

  const timedLines = useMemo(() => {
    if (lyricsData?.timed && lyricsData.timed.length > 0) {
      return lyricsData.timed.map((line) => ({
        timestampSeconds: line.timestamp_seconds,
        text: line.text,
      }))
    }
    return parseRawLrc(lyricsData?.plain ?? lyricsData?.lyrics)
  }, [lyricsData])

  const resolvedLyrics = useMemo(
    () =>
      resolveFloatingLyricPair(
        timedLines,
        lyricsData?.plain ?? lyricsData?.lyrics,
        positionSeconds,
        current?.title,
        current?.artist,
      ),
    [timedLines, lyricsData, positionSeconds, current?.title, current?.artist],
  )

  const updatePrefs = useCallback((patch: Partial<FloatingPrefs>) => {
    setPrefs((prev) => {
      const next = { ...prev, ...patch }
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(PREF_STORAGE_KEY, JSON.stringify(next))
      }
      return next
    })
  }, [])

  // 窗口尺寸变化时自动将悬浮条钳制回安全可视区内
  useEffect(() => {
    if (!open || pipWindow) return
    const onResize = () => {
      const rect = containerRef.current?.getBoundingClientRect()
      setPos((prev) =>
        clampFloatingPosition(
          prev,
          { width: rect?.width ?? 540, height: rect?.height ?? 108 },
          { width: window.innerWidth, height: window.innerHeight },
        ),
      )
    }
    window.addEventListener('resize', onResize)
    return () => window.removeEventListener('resize', onResize)
  }, [open, pipWindow])

  // 关闭悬浮歌词时同步关闭已弹出的 Document PiP 窗口
  useEffect(() => {
    if (!open && pipWindow && !pipWindow.closed) {
      pipWindow.close()
      setPipWindow(null)
    }
  }, [open, pipWindow])

  // 组件卸载时确保不留僵尸 PiP 窗口
  useEffect(() => {
    return () => {
      if (pipWindow && !pipWindow.closed) {
        pipWindow.close()
      }
    }
  }, [pipWindow])

  const handleDragPointerDown = (e: React.PointerEvent<HTMLDivElement>) => {
    if (prefs.locked || e.button !== 0) return
    e.preventDefault()
    e.currentTarget.setPointerCapture(e.pointerId)
    dragRef.current = {
      pointerId: e.pointerId,
      offsetX: e.clientX - pos.x,
      offsetY: e.clientY - pos.y,
    }
  }

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    const rect = containerRef.current?.getBoundingClientRect()
    const next = clampFloatingPosition(
      { x: e.clientX - drag.offsetX, y: e.clientY - drag.offsetY },
      { width: rect?.width ?? 540, height: rect?.height ?? 108 },
      { width: window.innerWidth, height: window.innerHeight },
    )
    setPos(next)
  }

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    dragRef.current = null
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(POS_STORAGE_KEY, JSON.stringify(pos))
    }
  }

  const handleTogglePip = async () => {
    if (pipWindow && !pipWindow.closed) {
      pipWindow.close()
      setPipWindow(null)
      return
    }
    const pipApi = getDocumentPipApi()
    if (!pipApi) {
      onNotify('当前浏览器不支持独立桌面小窗，已保持页内悬浮歌词')
      return
    }
    try {
      const win = await pipApi.requestWindow({ width: 520, height: 144 })
      copyStylesToPipWindow(win)
      win.addEventListener('pagehide', () => {
        setPipWindow(null)
      })
      setPipWindow(win)
    } catch (err) {
      onNotify(
        `弹出独立小窗失败：${err instanceof Error ? err.message : String(err)}`,
      )
    }
  }

  if (!open) return null

  const canPopoutPip = getDocumentPipApi() != null

  const surfaceProps = {
    title: current?.title,
    artist: current?.artist,
    isPlaying,
    lyrics: resolvedLyrics,
    fontSize: prefs.fontSize,
    twoLine: prefs.twoLine,
    locked: prefs.locked,
    canPopoutPip,
    onPrev: stepPrev,
    onTogglePlay: togglePlay,
    onNext: () => stepNext(false),
    onStepFontSize: (delta: -1 | 1) =>
      updatePrefs({ fontSize: stepFloatingFontSize(prefs.fontSize, delta) }),
    onToggleTwoLine: () => updatePrefs({ twoLine: !prefs.twoLine }),
    onToggleLocked: () => updatePrefs({ locked: !prefs.locked }),
    onTogglePip: () => void handleTogglePip(),
    onClose: () => {
      if (pipWindow && !pipWindow.closed) {
        pipWindow.close()
        setPipWindow(null)
      }
      setOpen(false)
    },
  }

  // 已弹出浏览器原生 Document PiP 独立顶层小窗
  if (pipWindow && !pipWindow.closed) {
    return createPortal(
      <FloatingLyricsSurface {...surfaceProps} hostMode="pip" />,
      pipWindow.document.body,
    )
  }

  // 沉浸歌词页展开时自动隐藏页内悬浮条，避免画面出现两份歌词
  if (immersiveOpen) return null

  return (
    <div
      ref={containerRef}
      onPointerMove={handlePointerMove}
      onPointerUp={handlePointerUp}
      onPointerCancel={handlePointerUp}
      className="fixed z-[55]"
      style={{ left: `${pos.x}px`, top: `${pos.y}px` }}
    >
      <FloatingLyricsSurface
        {...surfaceProps}
        hostMode="inline"
        onDragHandlePointerDown={handleDragPointerDown}
      />
    </div>
  )
}
