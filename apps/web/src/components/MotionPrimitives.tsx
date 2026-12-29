import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from 'react'

/**
 * 极薄零依赖进退场挂载 Hook：打开时立刻挂载并在下一帧切入 `visible=true` 触发 CSS 入场过渡，
 * 关闭时保持挂载 `exitMs` 毫秒播完退场动画后再卸载。
 *
 * # 参数
 * - `open`：逻辑开关状态
 * - `exitMs`：退场过渡时长（毫秒，默认 `220`）
 *
 * # 返回值
 * - `{ mounted: boolean; visible: boolean }`：渲染挂载态与视觉展开态
 */
export function useAnimatedPresence(
  open: boolean,
  exitMs = 220,
): { mounted: boolean; visible: boolean } {
  const [mounted, setMounted] = useState(open)
  const [visible, setVisible] = useState(open)

  useEffect(() => {
    if (open) {
      setMounted(true)
      const raf = window.requestAnimationFrame(() => {
        setVisible(true)
      })
      return () => window.cancelAnimationFrame(raf)
    }
    setVisible(false)
    const timer = window.setTimeout(() => {
      setMounted(false)
    }, exitMs)
    return () => window.clearTimeout(timer)
  }, [open, exitMs])

  return { mounted: open || mounted, visible }
}

interface DrawerShellProps {
  open: boolean
  onClose: () => void
  ariaLabel: string
  widthClassName?: string
  children: ReactNode
}

/**
 * 统一右侧顶层抽屉壳（`z-[60]`，可平稳叠在主工作台与 `z-50` 沉浸歌词页之上，支持点遮罩关闭与平滑滑入滑出）。
 *
 * # 参数
 * - `open`：是否开启
 * - `onClose`：关闭回调
 * - `ariaLabel`：无障碍标题
 * - `widthClassName`：可选宽度类名（默认 `w-96 max-w-[94vw]`）
 * - `children`：抽屉内容
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function DrawerShell({
  open,
  onClose,
  ariaLabel,
  widthClassName = 'w-96 max-w-[94vw]',
  children,
}: DrawerShellProps) {
  const { mounted, visible } = useAnimatedPresence(open, 220)
  if (!mounted) return null

  const state = visible ? 'open' : 'closed'
  return (
    <div className="fixed inset-0 z-[60] flex justify-end">
      <button
        type="button"
        onClick={onClose}
        aria-label={`关闭${ariaLabel}遮罩`}
        data-state={state}
        className="melo-backdrop fixed inset-0 bg-black/30 backdrop-blur-[1px]"
      />
      <aside
        data-state={state}
        className={`melo-drawer-right relative z-10 flex h-full ${widthClassName} flex-col border-l`}
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-strong)',
          boxShadow: 'var(--shadow-overlay)',
        }}
        aria-label={ariaLabel}
      >
        {children}
      </aside>
    </div>
  )
}

interface PopoverShellProps {
  open: boolean
  onClose: () => void
  ariaLabel: string
  className?: string
  style?: CSSProperties
  children: ReactNode
}

/**
 * 统一浮层壳（`z-[60]`，带透明外部点击拦截层与微缩放淡入淡出过渡）。
 *
 * # 参数
 * - `open`：是否展示
 * - `onClose`：关闭回调
 * - `ariaLabel`：无障碍标题
 * - `className`：定位与尺寸类名
 * - `style`：可选附加内联样式（用于按按钮坐标动态锚定位置）
 * - `children`：浮层正文
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function PopoverShell({
  open,
  onClose,
  ariaLabel,
  className = 'fixed top-14 right-4 w-80',
  style,
  children,
}: PopoverShellProps) {
  const { mounted, visible } = useAnimatedPresence(open, 160)
  if (!mounted) return null

  const state = visible ? 'open' : 'closed'
  return (
    <div className="fixed inset-0 z-[60]">
      <button
        type="button"
        onClick={onClose}
        aria-label={`关闭${ariaLabel}`}
        className="fixed inset-0 cursor-default bg-transparent"
      />
      <div
        data-state={state}
        className={`melo-popover ${className} z-10 rounded-[10px] border p-3.5`}
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-strong)',
          boxShadow: 'var(--shadow-overlay)',
          ...style,
        }}
        role="dialog"
        aria-label={ariaLabel}
      >
        {children}
      </div>
    </div>
  )
}

export interface RangeSliderProps {
  /** 当前受控值。 */
  value: number
  /** 最小值（默认 `0`）。 */
  min?: number
  /** 最大值（默认 `100`）。 */
  max: number
  /** 步进（默认 `1`）。 */
  step?: number
  /** 实时变化回调（`commitOnRelease=false` 时每次变更立即触发；`true` 时仅在拖拽预览变更时可选通知）。 */
  onChange?: (value: number) => void
  /** 松手或键盘确认后提交回调（用于进度条拖动，避免流式播放时每像素重启转码）。 */
  onCommit?: (value: number) => void
  /** 是否启用拖拽态本地预览、松手再提交。 */
  commitOnRelease?: boolean
  /** 可选鼠标滚轮步进量（如音量滑块传 `5`）。 */
  wheelStep?: number
  /** 色彩表面风格：`theme` 跟随主题 token，`dark` 适配沉浸深色页。 */
  tone?: 'theme' | 'dark'
  /** 可选封面动态强调色（传入时联动已填充轨道、进度圆点与拖拽光晕）。 */
  accentColor?: string
  /** 无障碍标签。 */
  ariaLabel: string
  /** 拖拽或悬停时的自定义提示文本格式化函数（如 `82%` / `02:14`）。 */
  formatTooltip?: (value: number) => string
  /** 拖拽态变化通知（供外部同步显示预览时间）。 */
  onDragChange?: (dragging: boolean, previewValue: number) => void
  /** 容器附加类名。 */
  className?: string
}

/**
 * 统一可视化滑块组件（音量条与播放进度条共用）：
 * - 已填充高亮轨道 + 悬停/拖拽态手柄微放大 + 可选实时浮动气泡读数；
 * - 支持 `commitOnRelease`（进度条拖拽本地 60fps 预览、松手一次提交 Seek）与 `wheelStep`（音量滚轮微调）。
 *
 * # 参数
 * - `props`：滑块配置项
 *
 * # 返回值
 * - `JSX.Element`
 */
export function RangeSlider({
  value,
  min = 0,
  max,
  step = 1,
  onChange,
  onCommit,
  commitOnRelease = false,
  wheelStep,
  tone = 'theme',
  accentColor,
  ariaLabel,
  formatTooltip,
  onDragChange,
  className = '',
}: RangeSliderProps) {
  const [dragging, setDragging] = useState(false)
  const [hovered, setHovered] = useState(false)
  const [draft, setDraft] = useState(value)
  const draftRef = useRef(value)

  useEffect(() => {
    if (!dragging) {
      setDraft(value)
      draftRef.current = value
    }
  }, [value, dragging])

  const safeMax = max > min ? max : min + 1
  const displayValue = dragging ? draft : value
  const clamped = Math.max(min, Math.min(displayValue, safeMax))
  const percent = ((clamped - min) / (safeMax - min)) * 100

  const trackBg =
    tone === 'dark' ? 'rgba(255, 255, 255, 0.2)' : 'rgba(24, 32, 44, 0.14)'
  const fillBg =
    accentColor ?? (tone === 'dark' ? '#4e8df5' : 'var(--accent-primary)')
  const thumbBg = accentColor
    ? accentColor
    : tone === 'dark'
      ? '#ffffff'
      : 'var(--bg-surface)'
  const thumbBorder = accentColor
    ? tone === 'dark'
      ? 'rgba(255, 255, 255, 0.92)'
      : '#ffffff'
    : tone === 'dark'
      ? '#4e8df5'
      : 'var(--accent-primary)'

  const finishDrag = () => {
    if (!dragging) return
    const finalValue = draftRef.current
    setDragging(false)
    onDragChange?.(false, finalValue)
    if (commitOnRelease) {
      onCommit?.(finalValue)
    }
  }

  return (
    <div
      className={`group relative flex h-5 select-none items-center ${className}`}
    >
      {/* 视觉轨道与已填充高亮进度 */}
      <div
        className="pointer-events-none relative h-1 w-full overflow-hidden rounded-full transition-[height] duration-150 group-hover:h-1.5"
        style={{ background: trackBg }}
      >
        <div
          className="h-full rounded-full"
          style={{
            width: `${percent}%`,
            background: fillBg,
          }}
        />
      </div>

      {/* 视觉手柄（拖拽与悬停时平滑放大，仅用内联 transform 避免与 Tailwind v4 translate 属性叠加双倍偏移） */}
      <div
        className="pointer-events-none absolute top-1/2 rounded-full border-2 shadow-xs transition-transform duration-150"
        style={{
          left: `${percent}%`,
          width: dragging ? 14 : hovered ? 12 : 10,
          height: dragging ? 14 : hovered ? 12 : 10,
          background: thumbBg,
          borderColor: thumbBorder,
          boxShadow:
            accentColor && (dragging || hovered)
              ? `0 0 0 3px color-mix(in srgb, ${accentColor} 28%, transparent)`
              : undefined,
          transform: `translate(-50%, -50%) scale(${dragging ? 1.12 : 1})`,
          opacity: dragging || hovered ? 1 : 0.92,
        }}
      />

      {/* 拖拽或悬停时的轻量浮动数值气泡 */}
      {formatTooltip && (dragging || hovered) && (
        <div
          className="font-mono-num pointer-events-none absolute -top-6 -translate-x-1/2 rounded px-1.5 py-0.5 text-[10px] font-medium whitespace-nowrap shadow-sm"
          style={{
            left: `${Math.max(10, Math.min(90, percent))}%`,
            background:
              tone === 'dark'
                ? 'rgba(15, 23, 42, 0.92)'
                : 'var(--text-primary)',
            color: tone === 'dark' ? '#f8fafc' : 'var(--bg-surface)',
          }}
        >
          {formatTooltip(clamped)}
        </div>
      )}

      {/* 原生 range 保留完整键盘无障碍与跨端指针拖拽能力 */}
      <input
        type="range"
        min={min}
        max={safeMax}
        step={step}
        value={clamped}
        aria-label={ariaLabel}
        onMouseEnter={() => setHovered(true)}
        onMouseLeave={() => setHovered(false)}
        onWheel={(e) => {
          if (!wheelStep) return
          e.preventDefault()
          const delta = e.deltaY < 0 ? wheelStep : -wheelStep
          const next = Math.max(
            min,
            Math.min(safeMax, Math.round(value + delta)),
          )
          onChange?.(next)
          onCommit?.(next)
        }}
        onPointerDown={() => {
          setDragging(true)
          draftRef.current = value
          setDraft(value)
          onDragChange?.(true, value)
        }}
        onPointerUp={finishDrag}
        onPointerCancel={finishDrag}
        onBlur={finishDrag}
        onChange={(e) => {
          const next = Number(e.target.value)
          draftRef.current = next
          setDraft(next)
          if (commitOnRelease) {
            onDragChange?.(dragging, next)
            // 非指针拖动场景（如键盘左右方向键或无障碍直接调整）直接提交
            if (!dragging) {
              onCommit?.(next)
            }
          } else {
            onChange?.(next)
          }
        }}
        className="absolute inset-0 h-full w-full cursor-pointer opacity-0"
      />
    </div>
  )
}
