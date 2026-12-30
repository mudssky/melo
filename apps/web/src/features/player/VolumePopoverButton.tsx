import { Volume1, Volume2, VolumeX } from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import {
  type KeyboardEvent,
  type PointerEvent,
  useCallback,
  useEffect,
  useRef,
  useState,
  type WheelEvent,
} from 'react'
import { MOTION_DURATION, MOTION_EASE } from '../../components/MotionPrimitives'

interface VolumePopoverButtonProps {
  /** 当前音量（0-100）。 */
  volume: number
  /** 是否静音。 */
  muted: boolean
  /** 调整音量回调（0-100 整数）。 */
  onChangeVolume: (next: number) => void
  /** 切换静音状态回调。 */
  onToggleMute: () => void
  /** 按钮尺寸：主底栏用 `sm`（32px），沉浸页用 `md`（36px）。 */
  size?: 'sm' | 'md'
  /** 表面主题：主底栏用 `'theme'`，沉浸页按浅色/深色表面传入 `'light' | 'dark'`。 */
  surface?: 'theme' | 'light' | 'dark'
  /** 沉浸页动态主题强调色。 */
  accentColor?: string
  /** 沉浸页柔和强调底色。 */
  accentSoftColor?: string
  /** 按钮默认图标色。 */
  iconColor?: string
  /** 沉浸页封面主色 RGB，用于给毛玻璃浮窗叠加极柔和的同色系协调底色。 */
  tintRgb?: readonly [number, number, number]
}

/**
 * 紧凑单图标音量按钮 + 点击向上弹出的竖向音量调节浮窗（QQ 音乐式对称 5 键播控右翼）：
 * - 默认与左侧循环模式按钮完全同尺寸、透明无框，使中央主控区左右绝对对称；
 * - 点击弹出带底边居中尖角的竖向音量条，支持点击、指针拖拽、方向键微调与底部一键静音；
 * - 鼠标悬停按钮时直接滚轮也可快速微调音量（±5%）。
 */
export function VolumePopoverButton({
  volume,
  muted,
  onChangeVolume,
  onToggleMute,
  size = 'sm',
  surface = 'theme',
  accentColor,
  accentSoftColor,
  iconColor,
  tintRgb,
}: VolumePopoverButtonProps) {
  const [open, setOpen] = useState(false)
  const containerRef = useRef<HTMLDivElement | null>(null)
  const trackRef = useRef<HTMLDivElement | null>(null)
  const draggingRef = useRef(false)

  const displayVolume = muted
    ? 0
    : Math.max(0, Math.min(100, Math.round(volume)))
  const effectiveAccent = accentColor ?? 'var(--accent-primary)'
  const effectiveAccentSoft = accentSoftColor ?? 'var(--accent-soft)'

  // 点击浮窗外部或按 Esc 关闭（Esc 阻止冒泡，避免直接把整个沉浸页收起）
  useEffect(() => {
    if (!open) return
    const handlePointerDown = (event: globalThis.PointerEvent) => {
      if (
        containerRef.current &&
        !containerRef.current.contains(event.target as Node)
      ) {
        setOpen(false)
      }
    }
    const handleKeyDown = (event: globalThis.KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.stopPropagation()
        setOpen(false)
      }
    }
    window.addEventListener('pointerdown', handlePointerDown)
    window.addEventListener('keydown', handleKeyDown, true)
    return () => {
      window.removeEventListener('pointerdown', handlePointerDown)
      window.removeEventListener('keydown', handleKeyDown, true)
    }
  }, [open])

  const updateFromClientY = useCallback(
    (clientY: number) => {
      const track = trackRef.current
      if (!track) return
      const rect = track.getBoundingClientRect()
      if (rect.height <= 0) return
      const ratio = 1 - (clientY - rect.top) / rect.height
      const clamped = Math.max(0, Math.min(100, Math.round(ratio * 100)))
      onChangeVolume(clamped)
    },
    [onChangeVolume],
  )

  const handleTrackPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    event.preventDefault()
    draggingRef.current = true
    event.currentTarget.setPointerCapture?.(event.pointerId)
    updateFromClientY(event.clientY)
  }

  const handleTrackPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!draggingRef.current) return
    updateFromClientY(event.clientY)
  }

  const handleTrackPointerUp = (event: PointerEvent<HTMLDivElement>) => {
    if (!draggingRef.current) return
    draggingRef.current = false
    if (event.currentTarget.hasPointerCapture?.(event.pointerId)) {
      event.currentTarget.releasePointerCapture(event.pointerId)
    }
  }

  const handleWheel = (event: WheelEvent<HTMLElement>) => {
    event.preventDefault()
    const delta = event.deltaY < 0 ? 5 : -5
    const next = Math.max(0, Math.min(100, displayVolume + delta))
    onChangeVolume(next)
  }

  const handleSliderKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'ArrowUp' || event.key === 'ArrowRight') {
      event.preventDefault()
      onChangeVolume(Math.min(100, displayVolume + 5))
    } else if (event.key === 'ArrowDown' || event.key === 'ArrowLeft') {
      event.preventDefault()
      onChangeVolume(Math.max(0, displayVolume - 5))
    } else if (event.key === 'Home') {
      event.preventDefault()
      onChangeVolume(0)
    } else if (event.key === 'End') {
      event.preventDefault()
      onChangeVolume(100)
    }
  }

  const isDarkPanel = surface === 'dark'
  const isLightGlass = surface === 'light'
  const [tr, tg, tb] = tintRgb ?? [24, 32, 48]
  const panelBg = isDarkPanel
    ? tintRgb
      ? `rgba(${Math.round(tr * 0.22 + 14)}, ${Math.round(tg * 0.22 + 16)}, ${Math.round(tb * 0.22 + 22)}, 0.92)`
      : 'rgba(20, 24, 34, 0.92)'
    : isLightGlass
      ? tintRgb
        ? `rgba(${Math.round(tr * 0.08 + 236)}, ${Math.round(tg * 0.08 + 236)}, ${Math.round(tb * 0.08 + 236)}, 0.92)`
        : 'rgba(255, 255, 255, 0.92)'
      : 'var(--bg-surface)'
  const panelBorder = isDarkPanel
    ? tintRgb
      ? `rgba(${Math.min(255, Math.round(tr * 0.45 + 160))}, ${Math.min(255, Math.round(tg * 0.45 + 160))}, ${Math.min(255, Math.round(tb * 0.45 + 160))}, 0.22)`
      : 'rgba(255, 255, 255, 0.14)'
    : isLightGlass
      ? tintRgb
        ? `rgba(${tr}, ${tg}, ${tb}, 0.18)`
        : 'rgba(24, 32, 44, 0.12)'
      : 'var(--border-strong)'
  const panelText = isDarkPanel
    ? 'rgba(243, 246, 249, 0.85)'
    : isLightGlass
      ? 'rgba(24, 32, 44, 0.78)'
      : 'var(--text-secondary)'
  const trackBg = isDarkPanel
    ? 'rgba(255, 255, 255, 0.16)'
    : isLightGlass
      ? 'rgba(24, 32, 44, 0.12)'
      : 'var(--border-strong)'

  const btnSizeClass = size === 'md' ? 'h-9 w-9' : 'h-8 w-8'
  const iconSizeClass = size === 'md' ? 'h-[18px] w-[18px]' : 'h-4 w-4'
  const VolumeIcon =
    displayVolume === 0 ? VolumeX : displayVolume < 50 ? Volume1 : Volume2

  return (
    <div ref={containerRef} className="relative inline-flex items-center">
      <button
        type="button"
        onClick={() => setOpen((prev) => !prev)}
        onWheel={handleWheel}
        aria-label="音量调节"
        aria-expanded={open}
        aria-haspopup="dialog"
        title={`音量 ${displayVolume}%（点击调节，滚轮微调）`}
        className={`melo-pressable inline-flex ${btnSizeClass} items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]`}
        style={{
          color:
            open || muted
              ? effectiveAccent
              : (iconColor ?? 'var(--text-secondary)'),
          background: open ? effectiveAccentSoft : undefined,
        }}
      >
        <VolumeIcon className={iconSizeClass} />
      </button>

      <AnimatePresence>
        {open && (
          <div className="absolute bottom-full left-1/2 z-50 mb-3 -translate-x-1/2">
            <m.div
              key="volume-popover"
              role="dialog"
              aria-label="音量调节浮窗"
              onWheel={handleWheel}
              initial={{ opacity: 0, y: 8, scale: 0.94 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: 6, scale: 0.95 }}
              transition={{ duration: MOTION_DURATION.fast, ease: MOTION_EASE }}
              className="relative flex w-12 flex-col items-center gap-2 rounded-xl border px-2 py-3 shadow-xl backdrop-blur-md"
              style={{
                transformOrigin: 'bottom center',
                background: panelBg,
                borderColor: panelBorder,
                color: panelText,
              }}
            >
              <span className="font-mono-num select-none text-[10.5px] font-medium">
                {displayVolume}%
              </span>

              <div
                ref={trackRef}
                role="slider"
                tabIndex={0}
                aria-label="音量滑块"
                aria-orientation="vertical"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={displayVolume}
                onPointerDown={handleTrackPointerDown}
                onPointerMove={handleTrackPointerMove}
                onPointerUp={handleTrackPointerUp}
                onKeyDown={handleSliderKeyDown}
                className="relative flex h-24 w-6 cursor-pointer touch-none items-center justify-center outline-none"
              >
                <div
                  className="relative h-full w-1.5 rounded-full"
                  style={{ background: trackBg }}
                >
                  <div
                    className="absolute inset-x-0 bottom-0 rounded-full"
                    style={{
                      height: `${displayVolume}%`,
                      background: effectiveAccent,
                    }}
                  />
                  <div
                    className="pointer-events-none absolute left-1/2 h-3 w-3 -translate-x-1/2 translate-y-1/2 rounded-full border-2 border-white shadow-sm"
                    style={{
                      bottom: `${displayVolume}%`,
                      background: effectiveAccent,
                    }}
                  />
                </div>
              </div>

              <button
                type="button"
                onClick={onToggleMute}
                aria-label={muted ? '取消静音' : '静音'}
                title={muted ? '取消静音' : '静音'}
                className="melo-pressable inline-flex h-7 w-7 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{
                  color: muted ? effectiveAccent : panelText,
                }}
              >
                <VolumeIcon className="h-3.5 w-3.5" />
              </button>

              {/* 底部居中尖角，精准指向喇叭图标 */}
              <span
                aria-hidden="true"
                className="pointer-events-none absolute -bottom-[5px] left-1/2 h-2.5 w-2.5 -translate-x-1/2 rotate-45 border-r border-b"
                style={{
                  background: panelBg,
                  borderColor: panelBorder,
                }}
              />
            </m.div>
          </div>
        )}
      </AnimatePresence>
    </div>
  )
}
