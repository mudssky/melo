import { AnimatePresence, m } from 'motion/react'
import type React from 'react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createPortal } from 'react-dom'
import { MOTION_DURATION, MOTION_EASE } from '../../components/MotionPrimitives'
import { computeWordProgress, type RichLyricLine } from '../../lib/lyrics'
import type { DocumentPictureInPictureApi } from '../../types/window'
import { useActiveLyricIndex } from './AnimatedLyricLine'
import { getLivePlaybackSeconds } from './audioAnalyser'
import {
  clampFloatingPosition,
  clampFloatingSize,
  type FloatingLyricsFontSize,
  FloatingLyricsSurface,
  resolveFloatingLyricPair,
  stepFloatingFontSize,
} from './FloatingLyricsSurface'
import {
  buildLyricsFontStack,
  ensureCustomLyricsFontLoaded,
} from './lyricsFontLoader'
import { usePlayerSkinStore } from './playerSkinStore'
import { usePlayerStore } from './playerStore'
import { useRichSongLyrics } from './useSongLyrics'

const POS_STORAGE_KEY = 'melo.v2.floatingLyrics.pos'
const SIZE_STORAGE_KEY = 'melo.v2.floatingLyrics.size'
const PREF_STORAGE_KEY = 'melo.v2.floatingLyrics.pref'
const DEFAULT_SIZE = { width: 540, height: 112 }

type ResizeEdge = 'e' | 'w' | 's' | 'se'

interface FloatingPrefs {
  fontSize: FloatingLyricsFontSize
  twoLine: boolean
  locked: boolean
}

function getDocumentPipApi(): DocumentPictureInPictureApi | null {
  if (typeof window === 'undefined') return null
  const api = window.documentPictureInPicture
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

function readInitialSize(): { width: number; height: number } {
  if (typeof window === 'undefined') return DEFAULT_SIZE
  try {
    const raw = window.localStorage.getItem(SIZE_STORAGE_KEY)
    if (!raw) {
      return clampFloatingSize(DEFAULT_SIZE, {
        width: window.innerWidth,
        height: window.innerHeight,
      })
    }
    const parsed = JSON.parse(raw) as { width?: number; height?: number }
    if (typeof parsed.width === 'number' && typeof parsed.height === 'number') {
      return clampFloatingSize(
        { width: parsed.width, height: parsed.height },
        { width: window.innerWidth, height: window.innerHeight },
      )
    }
  } catch {
    // 忽略异常缓存
  }
  return clampFloatingSize(DEFAULT_SIZE, {
    width: window.innerWidth,
    height: window.innerHeight,
  })
}

function readInitialPosition(size: { width: number; height: number }): {
  x: number
  y: number
} {
  if (typeof window === 'undefined') return { x: 24, y: 24 }
  const defaultPos = {
    x: Math.max(16, Math.round((window.innerWidth - size.width) / 2)),
    y: Math.max(16, window.innerHeight - size.height - 92),
  }
  try {
    const raw = window.localStorage.getItem(POS_STORAGE_KEY)
    if (!raw) return defaultPos
    const parsed = JSON.parse(raw) as { x?: number; y?: number }
    if (typeof parsed.x === 'number' && typeof parsed.y === 'number') {
      return clampFloatingPosition({ x: parsed.x, y: parsed.y }, size, {
        width: window.innerWidth,
        height: window.innerHeight,
      })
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
 * - 支持页内 60fps 自由拖拽移动 + 左/右/底/右下角自由拖动缩放尺寸，自动记忆位置、尺寸与样式偏好；
 * - 支持一键弹出浏览器原生 Document Picture-in-Picture 独立置顶小窗（系统自带缩放，切应用/最小化浏览器不消失）；
 * - 沉浸歌词页打开时自动隐藏页内悬浮条，避免重叠（已弹出的系统级 PiP 独立窗继续保留）。
 *
 * # 参数
 * - `onNotify`：轻量提示回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
function supportsVideoPip(): boolean {
  if (
    typeof document === 'undefined' ||
    typeof HTMLVideoElement === 'undefined'
  ) {
    return false
  }
  return Boolean(
    document.pictureInPictureEnabled &&
      typeof HTMLVideoElement.prototype.requestPictureInPicture === 'function',
  )
}

/** 将当前歌词与逐字进度绘制到离屏 Canvas，供普通 HTTP 环境下的系统级 Video 画中画实时播放。 */
function paintLyricsToPipCanvas(
  canvas: HTMLCanvasElement,
  params: {
    title: string
    primary: string
    secondary: string | null
    twoLine: boolean
    synced: boolean
    activeRichLine: RichLyricLine | null
    liveTimeSeconds: number
    lyricsFontStack: string
    lyricsFontWeight: number
  },
): void {
  const ctx = canvas.getContext('2d')
  if (!ctx) return
  const w = canvas.width
  const h = canvas.height

  // 深色磨砂渐变底
  const bg = ctx.createLinearGradient(0, 0, w, h)
  bg.addColorStop(0, '#161922')
  bg.addColorStop(0.55, '#1d2230')
  bg.addColorStop(1, '#141720')
  ctx.fillStyle = bg
  ctx.fillRect(0, 0, w, h)

  // 顶部柔和极光微光条
  const glow = ctx.createRadialGradient(w * 0.5, 0, 10, w * 0.5, 0, w * 0.55)
  glow.addColorStop(0, 'rgba(245, 185, 66, 0.16)')
  glow.addColorStop(1, 'rgba(245, 185, 66, 0)')
  ctx.fillStyle = glow
  ctx.fillRect(0, 0, w, h)

  // 顶栏曲目标题
  ctx.textAlign = 'center'
  ctx.textBaseline = 'middle'
  ctx.font = '500 18px system-ui, -apple-system, "PingFang SC", sans-serif'
  ctx.fillStyle = 'rgba(255, 255, 255, 0.58)'
  ctx.fillText(params.title.slice(0, 48), w / 2, 34, w - 48)

  // 主行逐字柔滑扫色歌词
  const mainY = params.twoLine && params.secondary ? 104 : 118
  const primaryWeight = Math.min(700, params.lyricsFontWeight + 100)
  const secondaryWeight = params.lyricsFontWeight === 600 ? 500 : 400
  const primaryFont = `${primaryWeight} 34px ${params.lyricsFontStack}`
  ctx.font = primaryFont

  const rich = params.activeRichLine
  if (rich && params.synced && rich.words.length > 0) {
    const fullText = rich.words.map((item) => item.word).join('')
    const fullW = ctx.measureText(fullText).width
    const maxW = w - 56
    const scale = fullW > maxW && fullW > 0 ? maxW / fullW : 1
    ctx.save()
    ctx.translate(w / 2, mainY)
    ctx.scale(scale, scale)
    let cursorX = -fullW / 2
    ctx.textAlign = 'left'
    for (const word of rich.words) {
      const wordW = ctx.measureText(word.word).width
      const p = computeWordProgress(word, params.liveTimeSeconds)
      if (p >= 1) {
        ctx.fillStyle = '#ffd87a'
      } else if (p <= 0) {
        ctx.fillStyle = 'rgba(255, 255, 255, 0.52)'
      } else {
        const splitX = cursorX + wordW * p
        const grad = ctx.createLinearGradient(
          cursorX,
          0,
          cursorX + Math.max(1, wordW),
          0,
        )
        const stopMid = Math.max(0, Math.min(1, p))
        const stopFade = Math.max(0, Math.min(1, p + 0.14))
        grad.addColorStop(0, '#ffd87a')
        grad.addColorStop(stopMid, '#ffd87a')
        grad.addColorStop(stopFade, 'rgba(255, 255, 255, 0.52)')
        grad.addColorStop(1, 'rgba(255, 255, 255, 0.52)')
        ctx.fillStyle = grad
        void splitX
      }
      ctx.fillText(word.word, cursorX, 0)
      cursorX += wordW
    }
    ctx.restore()
  } else {
    ctx.fillStyle = params.synced ? '#fff4d6' : '#f1f3f5'
    ctx.fillText(params.primary, w / 2, mainY, w - 56)
  }

  // 次行下一句预览
  if (params.twoLine && params.secondary) {
    ctx.textAlign = 'center'
    ctx.font = `${secondaryWeight} 22px ${params.lyricsFontStack}`
    ctx.fillStyle = 'rgba(255, 255, 255, 0.54)'
    ctx.fillText(params.secondary, w / 2, 162, w - 64)
  }
}

export function FloatingLyrics({ onNotify }: FloatingLyricsProps) {
  const open = usePlayerStore((s) => s.floatingLyricsOpen)
  const setOpen = usePlayerStore((s) => s.setFloatingLyricsOpen)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  // 悬浮歌词未开启时停止订阅 4Hz 进度，避免主页面空转重渲染
  const positionSeconds = usePlayerStore((s) =>
    s.floatingLyricsOpen ? s.positionSeconds : 0,
  )
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const lyricsFontFamily = usePlayerSkinStore((s) => s.lyricsFontFamily)
  const lyricsFontId = usePlayerSkinStore((s) => s.lyricsFontId)
  const lyricsFontWeight = usePlayerSkinStore((s) => s.lyricsFontWeight)
  const lyricsFontStack =
    buildLyricsFontStack(lyricsFontFamily) ??
    'system-ui, -apple-system, "PingFang SC", sans-serif'

  const [prefs, setPrefs] = useState<FloatingPrefs>(readInitialPrefs)
  const [size, setSize] = useState<{ width: number; height: number }>(
    readInitialSize,
  )
  const sizeRef = useRef(size)
  sizeRef.current = size
  const [pos, setPos] = useState<{ x: number; y: number }>(() =>
    readInitialPosition(readInitialSize()),
  )
  const [pipWindow, setPipWindow] = useState<Window | null>(null)
  const [videoPipActive, setVideoPipActive] = useState(false)
  const pipCanvasRef = useRef<HTMLCanvasElement | null>(null)
  const pipVideoRef = useRef<HTMLVideoElement | null>(null)
  const containerRef = useRef<HTMLDivElement | null>(null)
  const dragRef = useRef<{
    pointerId: number
    offsetX: number
    offsetY: number
  } | null>(null)
  const resizeRef = useRef<{
    pointerId: number
    edge: ResizeEdge
    startX: number
    startY: number
    startPos: { x: number; y: number }
    startSize: { width: number; height: number }
  } | null>(null)

  const current =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  const { data: lyricsData, timedLines } = useRichSongLyrics(
    current?.id,
    open,
    current?.durationSeconds,
  )

  // 顶层仅追踪行索引切换（~0.25Hz），彻底消除悬浮歌词容器的 60fps 全树重渲染；
  // 逐字扫色 60fps 仅在当前激活的 AnimatedLyricLine 或 Video PiP 离屏 Canvas 内部独立推进。
  const activeLyricIdx = useActiveLyricIndex(
    open && timedLines.length > 0,
    isPlaying,
    timedLines,
    positionSeconds,
  )

  const activeRichLine = useMemo(() => {
    if (timedLines.length === 0 || activeLyricIdx < 0) return null
    return timedLines[activeLyricIdx] ?? null
  }, [timedLines, activeLyricIdx])

  const resolvedLyrics = useMemo(() => {
    if (timedLines.length > 0) {
      const idx = Math.max(0, activeLyricIdx)
      const currentLine = timedLines[idx]?.text ?? ''
      const nextLine = timedLines[idx + 1]?.text ?? null
      return {
        primary: currentLine || current?.title || '纯音乐，请欣赏',
        secondary: nextLine,
        synced: true,
      }
    }
    return resolveFloatingLyricPair(
      timedLines,
      lyricsData?.plain ?? lyricsData?.lyrics,
      0,
      current?.title,
      current?.artist,
    )
  }, [timedLines, activeLyricIdx, lyricsData, current?.title, current?.artist])

  const updatePrefs = useCallback((patch: Partial<FloatingPrefs>) => {
    setPrefs((prev) => {
      const next = { ...prev, ...patch }
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(PREF_STORAGE_KEY, JSON.stringify(next))
      }
      return next
    })
  }, [])

  // 窗口尺寸变化时自动将悬浮条宽高与位置钳制回安全可视区内
  useEffect(() => {
    if (!open || pipWindow) return
    const onResize = () => {
      const viewport = {
        width: window.innerWidth,
        height: window.innerHeight,
      }
      const clampedSize = clampFloatingSize(sizeRef.current, viewport)
      setSize(clampedSize)
      setPos((prevPos) => clampFloatingPosition(prevPos, clampedSize, viewport))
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

  // 当使用服务端自定义字体时，同时向主文档与已弹出的 Document PiP 窗口注入 FontFace
  useEffect(() => {
    if (!open || lyricsFontId == null || !lyricsFontFamily) return
    void ensureCustomLyricsFontLoaded(lyricsFontId, lyricsFontFamily, document)
    if (pipWindow && !pipWindow.closed) {
      void ensureCustomLyricsFontLoaded(
        lyricsFontId,
        lyricsFontFamily,
        pipWindow.document,
      )
    }
  }, [open, lyricsFontId, lyricsFontFamily, pipWindow])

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
    containerRef.current?.setPointerCapture(e.pointerId)
    dragRef.current = {
      pointerId: e.pointerId,
      offsetX: e.clientX - pos.x,
      offsetY: e.clientY - pos.y,
    }
  }

  const handleResizePointerDown = (
    edge: ResizeEdge,
    e: React.PointerEvent<HTMLDivElement>,
  ) => {
    if (prefs.locked || e.button !== 0) return
    e.preventDefault()
    e.stopPropagation()
    containerRef.current?.setPointerCapture(e.pointerId)
    resizeRef.current = {
      pointerId: e.pointerId,
      edge,
      startX: e.clientX,
      startY: e.clientY,
      startPos: pos,
      startSize: size,
    }
  }

  const handlePointerMove = (e: React.PointerEvent<HTMLDivElement>) => {
    const viewport = { width: window.innerWidth, height: window.innerHeight }

    const resize = resizeRef.current
    if (resize && resize.pointerId === e.pointerId) {
      const dx = e.clientX - resize.startX
      const dy = e.clientY - resize.startY
      let nextW = resize.startSize.width
      let nextH = resize.startSize.height
      let nextX = resize.startPos.x
      const nextY = resize.startPos.y

      if (resize.edge === 'e' || resize.edge === 'se') {
        nextW = resize.startSize.width + dx
      }
      if (resize.edge === 'w') {
        nextW = resize.startSize.width - dx
      }
      if (resize.edge === 's' || resize.edge === 'se') {
        nextH = resize.startSize.height + dy
      }

      const clampedSize = clampFloatingSize(
        { width: nextW, height: nextH },
        viewport,
      )
      if (resize.edge === 'w') {
        const appliedDeltaW = clampedSize.width - resize.startSize.width
        nextX = resize.startPos.x - appliedDeltaW
      }
      const clampedPos = clampFloatingPosition(
        { x: nextX, y: nextY },
        clampedSize,
        viewport,
      )
      setSize(clampedSize)
      setPos(clampedPos)
      return
    }

    const drag = dragRef.current
    if (!drag || drag.pointerId !== e.pointerId) return
    const next = clampFloatingPosition(
      { x: e.clientX - drag.offsetX, y: e.clientY - drag.offsetY },
      size,
      viewport,
    )
    setPos(next)
  }

  const handlePointerUp = (e: React.PointerEvent<HTMLDivElement>) => {
    if (resizeRef.current && resizeRef.current.pointerId === e.pointerId) {
      resizeRef.current = null
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(SIZE_STORAGE_KEY, JSON.stringify(size))
        window.localStorage.setItem(POS_STORAGE_KEY, JSON.stringify(pos))
      }
      return
    }
    if (dragRef.current && dragRef.current.pointerId === e.pointerId) {
      dragRef.current = null
      if (typeof window !== 'undefined') {
        window.localStorage.setItem(POS_STORAGE_KEY, JSON.stringify(pos))
      }
    }
  }

  const positionSecondsRef = useRef(positionSeconds)
  positionSecondsRef.current = positionSeconds

  // Video 画中画激活时，直接通过 rAF 将实时逐字歌词绘制到离屏 Canvas（不触发 React setState）
  useEffect(() => {
    if (!videoPipActive) return
    const canvas = pipCanvasRef.current
    if (!canvas) return
    const titleText = current
      ? `${current.title}${current.artist ? ` · ${current.artist}` : ''}`
      : 'Melo 悬浮歌词'

    const drawFrame = () => {
      paintLyricsToPipCanvas(canvas, {
        title: titleText,
        primary: resolvedLyrics.primary,
        secondary: resolvedLyrics.secondary,
        twoLine: prefs.twoLine,
        synced: resolvedLyrics.synced,
        activeRichLine,
        liveTimeSeconds: getLivePlaybackSeconds(positionSecondsRef.current),
        lyricsFontStack,
        lyricsFontWeight,
      })
    }

    drawFrame()
    if (!isPlaying || !activeRichLine || activeRichLine.words.length === 0) {
      return
    }
    let rafId = 0
    const tick = () => {
      drawFrame()
      rafId = window.requestAnimationFrame(tick)
    }
    rafId = window.requestAnimationFrame(tick)
    return () => {
      window.cancelAnimationFrame(rafId)
    }
  }, [
    videoPipActive,
    isPlaying,
    current,
    resolvedLyrics,
    prefs.twoLine,
    activeRichLine,
    lyricsFontStack,
    lyricsFontWeight,
  ])

  const stopVideoPipStream = useCallback((video: HTMLVideoElement | null) => {
    if (!video) return
    const media = video.srcObject
    if (media && 'getTracks' in media) {
      for (const track of media.getTracks()) {
        track.stop()
      }
    }
    video.pause()
    video.srcObject = null
  }, [])

  const closeVideoPip = useCallback(() => {
    if (
      typeof document !== 'undefined' &&
      document.pictureInPictureElement &&
      document.pictureInPictureElement === pipVideoRef.current
    ) {
      void document.exitPictureInPicture().catch(() => {})
    }
    stopVideoPipStream(pipVideoRef.current)
    setVideoPipActive(false)
  }, [stopVideoPipStream])

  useEffect(() => {
    return () => {
      closeVideoPip()
    }
  }, [closeVideoPip])

  const handleTogglePip = async () => {
    if (pipWindow && !pipWindow.closed) {
      pipWindow.close()
      setPipWindow(null)
      return
    }
    if (videoPipActive) {
      closeVideoPip()
      return
    }

    const docPipApi = getDocumentPipApi()
    if (docPipApi) {
      try {
        const win = await docPipApi.requestWindow({
          width: Math.max(420, Math.min(720, size.width)),
          height: Math.max(120, Math.min(220, size.height + 24)),
        })
        copyStylesToPipWindow(win)
        win.addEventListener('pagehide', () => {
          setPipWindow(null)
        })
        setPipWindow(win)
        return
      } catch (err) {
        onNotify(
          `弹出独立小窗失败：${err instanceof Error ? err.message : String(err)}`,
        )
        return
      }
    }

    // 普通 HTTP（如 http://melo.internal）浏览器禁用了 Document PiP，自动降级为原生 Video 画中画（同样支持跨分屏/切应用系统级置顶！）
    if (supportsVideoPip()) {
      try {
        let canvas = pipCanvasRef.current
        if (!canvas) {
          canvas = document.createElement('canvas')
          canvas.width = 760
          canvas.height = 200
          pipCanvasRef.current = canvas
        }
        const titleText = current
          ? `${current.title}${current.artist ? ` · ${current.artist}` : ''}`
          : 'Melo 悬浮歌词'
        paintLyricsToPipCanvas(canvas, {
          title: titleText,
          primary: resolvedLyrics.primary,
          secondary: resolvedLyrics.secondary,
          twoLine: prefs.twoLine,
          synced: resolvedLyrics.synced,
          activeRichLine,
          liveTimeSeconds: getLivePlaybackSeconds(positionSeconds),
          lyricsFontStack,
          lyricsFontWeight,
        })

        let video = pipVideoRef.current
        if (!video) {
          video = document.createElement('video')
          video.muted = true
          video.playsInline = true
          video.addEventListener('leavepictureinpicture', () => {
            stopVideoPipStream(pipVideoRef.current)
            setVideoPipActive(false)
          })
          pipVideoRef.current = video
        }
        stopVideoPipStream(video)
        const stream = canvas.captureStream(30)
        video.srcObject = stream
        await video.play()
        await video.requestPictureInPicture()
        setVideoPipActive(true)
        onNotify('✓ 已弹出系统级画中画悬浮歌词（切分屏/切应用也会置顶）')
        return
      } catch (err) {
        onNotify(
          `画中画弹出失败：${err instanceof Error ? err.message : String(err)}`,
        )
        return
      }
    }

    onNotify('当前浏览器不支持系统级画中画小窗，已保持页内悬浮歌词')
  }

  const canPopoutPip = getDocumentPipApi() != null || supportsVideoPip()

  const surfaceProps = {
    title: current?.title,
    artist: current?.artist,
    isPlaying,
    lyrics: resolvedLyrics,
    activeRichLine,
    fontSize: prefs.fontSize,
    lyricsFontFamily,
    lyricsFontWeight,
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
      if (videoPipActive) {
        closeVideoPip()
      }
      setOpen(false)
    },
  }

  // 已弹出浏览器原生 Document PiP 独立顶层小窗
  if (open && pipWindow && !pipWindow.closed) {
    return createPortal(
      <FloatingLyricsSurface {...surfaceProps} hostMode="pip" />,
      pipWindow.document.body,
    )
  }

  const showInline = open && !videoPipActive

  return (
    <AnimatePresence>
      {showInline && (
        <m.div
          key="floating-lyrics-inline"
          ref={containerRef}
          onPointerMove={handlePointerMove}
          onPointerUp={handlePointerUp}
          onPointerCancel={handlePointerUp}
          initial={{ opacity: 0, y: 12, scale: 0.96 }}
          animate={{ opacity: 1, y: 0, scale: 1 }}
          exit={{ opacity: 0, y: 10, scale: 0.96 }}
          transition={{ duration: MOTION_DURATION.base, ease: MOTION_EASE }}
          className="group/resize fixed z-[58]"
          style={{
            left: `${pos.x}px`,
            top: `${pos.y}px`,
            width: `${size.width}px`,
            height: `${size.height}px`,
          }}
        >
          <FloatingLyricsSurface
            {...surfaceProps}
            hostMode="inline"
            onDragHandlePointerDown={handleDragPointerDown}
          />

          {/* 未锁定时提供左/右/底/右下角自由拖动缩放句柄 */}
          {!prefs.locked && (
            <>
              <div
                onPointerDown={(e) => handleResizePointerDown('w', e)}
                title="拖动调节宽度"
                className="absolute inset-y-2 left-0 w-2 cursor-ew-resize"
              />
              <div
                onPointerDown={(e) => handleResizePointerDown('e', e)}
                title="拖动调节宽度"
                className="absolute inset-y-2 right-0 w-2 cursor-ew-resize"
              />
              <div
                onPointerDown={(e) => handleResizePointerDown('s', e)}
                title="拖动调节高度"
                className="absolute inset-x-3 bottom-0 h-2 cursor-ns-resize"
              />
              <div
                onPointerDown={(e) => handleResizePointerDown('se', e)}
                title="拖动调节宽高"
                className="absolute right-0.5 bottom-0.5 flex h-4 w-4 cursor-nwse-resize items-end justify-end p-1 opacity-0 transition-opacity group-hover/resize:opacity-80"
              >
                <span className="block h-2 w-2 rounded-br border-r-2 border-b-2 border-white/55" />
              </div>
            </>
          )}
        </m.div>
      )}
    </AnimatePresence>
  )
}
