import {
  AnimatePresence,
  domLayout,
  LazyMotion,
  MotionConfig,
  m,
} from 'motion/react'
import {
  type CSSProperties,
  type ReactNode,
  useEffect,
  useRef,
  useState,
} from 'react'
import { useSkinStore } from '../features/theme/skinStore'

/** 克制精致标准缓动曲线（Apple Music / Linear 风格的柔和阻尼感）。 */
export const MOTION_EASE = [0.22, 1, 0.36, 1] as const

/** 统一动效时长（秒）。 */
export const MOTION_DURATION = {
  instant: 0.12,
  fast: 0.16,
  base: 0.22,
  slow: 0.3,
} as const

/** 分段 Tab / 导航滑动指示器专用阻尼弹簧。 */
export const MOTION_SPRING_TAB = {
  type: 'spring' as const,
  stiffness: 520,
  damping: 38,
  mass: 0.75,
}

/** 柔顺大表面弹簧（抽屉/沉浸页/封面状态切换）。 */
export const MOTION_SPRING_GENTLE = {
  type: 'spring' as const,
  stiffness: 340,
  damping: 34,
  mass: 0.9,
}

/**
 * 全局动效上下文提供者：
 * - 统一挂载 `<LazyMotion features={domLayout}>`（包含进退场、手势与 `layoutId` 滑块，剔除重型拖拽引擎）；
 * - 订阅 `skinStore.motionMode`，把「跟随系统 / 标准 / 减弱」实时同步到 `<MotionConfig reducedMotion>`。
 *
 * # 参数
 * - `children`：子树节点
 *
 * # 返回值
 * - `JSX.Element`
 */
export function AppMotionProvider({ children }: { children: ReactNode }) {
  const motionMode = useSkinStore((s) => s.motionMode)
  const reducedMotion =
    motionMode === 'reduced'
      ? 'always'
      : motionMode === 'full'
        ? 'never'
        : 'user'

  return (
    <MotionConfig
      reducedMotion={reducedMotion}
      transition={{ duration: MOTION_DURATION.base, ease: MOTION_EASE }}
    >
      <LazyMotion features={domLayout}>{children}</LazyMotion>
    </MotionConfig>
  )
}

interface EscapeDismissEntry {
  id: symbol
  onClose: () => void
}

const escapeDismissStack: EscapeDismissEntry[] = []
let escapeListenerAttached = false

function handleGlobalEscapeCapture(event: KeyboardEvent): void {
  if (event.key !== 'Escape') return
  const top = escapeDismissStack[escapeDismissStack.length - 1]
  if (!top) return
  event.preventDefault()
  event.stopImmediatePropagation()
  top.onClose()
}

function syncGlobalEscapeListener(): void {
  if (typeof window === 'undefined') return
  if (escapeDismissStack.length > 0 && !escapeListenerAttached) {
    window.addEventListener('keydown', handleGlobalEscapeCapture, {
      capture: true,
    })
    escapeListenerAttached = true
  } else if (escapeDismissStack.length === 0 && escapeListenerAttached) {
    window.removeEventListener('keydown', handleGlobalEscapeCapture, {
      capture: true,
    })
    escapeListenerAttached = false
  }
}

/**
 * 顶层浮层 `Escape` 唯一消费栈：
 * 按打开先后维护全局栈，按下 `Esc` 时在 capture 阶段只关闭最顶层弹层并阻止穿透至底层沉浸页或主窗口监听器。
 */
export function useEscapeDismiss(
  open: boolean,
  onClose: () => void,
  enabled = true,
): void {
  const onCloseRef = useRef(onClose)
  onCloseRef.current = onClose

  useEffect(() => {
    if (!open || !enabled) return
    const id = Symbol('escape-dismiss')
    const entry: EscapeDismissEntry = {
      id,
      onClose: () => onCloseRef.current(),
    }
    escapeDismissStack.push(entry)
    syncGlobalEscapeListener()
    return () => {
      const idx = escapeDismissStack.findIndex((item) => item.id === id)
      if (idx >= 0) {
        escapeDismissStack.splice(idx, 1)
      }
      syncGlobalEscapeListener()
    }
  }, [open, enabled])
}

interface DrawerShellProps {
  open: boolean
  onClose: () => void
  ariaLabel: string
  widthClassName?: string
  zIndexClassName?: string
  /** 是否在抽屉打开时响应顶层 `Escape` 关闭（默认 `true`）。 */
  closeOnEsc?: boolean
  children: ReactNode
}

/**
 * 统一右侧顶层抽屉壳（基于 `motion/react` 的 `AnimatePresence`，彻底解决懒加载首次打开跳帧问题）：
 * - 遮罩柔和淡入淡出 + 右侧面板轻阻尼滑入；
 * - 遮罩统一使用纯半透明压暗（禁用全屏 `backdrop-blur`，避免 macOS Chrome Metal/Dawn 管线卡顿），可平稳叠在主工作台与 `z-50` 沉浸歌词页之上。
 *
 * # 参数
 * - `open`：是否开启
 * - `onClose`：关闭回调
 * - `ariaLabel`：无障碍标题
 * - `widthClassName`：可选宽度类名（默认 `w-96 max-w-[94vw]`）
 * - `zIndexClassName`：可选层级类名（默认 `z-[60]`）
 * - `closeOnEsc`：是否开启 Esc 关闭（默认 `true`）
 * - `children`：抽屉内容
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DrawerShell({
  open,
  onClose,
  ariaLabel,
  widthClassName = 'w-96 max-w-[94vw]',
  zIndexClassName = 'z-[60]',
  closeOnEsc = true,
  children,
}: DrawerShellProps) {
  useEscapeDismiss(open, onClose, closeOnEsc)
  return (
    <AnimatePresence>
      {open && (
        <div
          key="drawer-shell"
          className={`fixed inset-0 ${zIndexClassName} flex justify-end`}
        >
          <m.button
            type="button"
            onClick={onClose}
            aria-label={`关闭${ariaLabel}遮罩`}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: MOTION_DURATION.base, ease: MOTION_EASE }}
            className="fixed inset-0 bg-black/45"
          />
          <m.aside
            initial={{ opacity: 0, x: 72 }}
            animate={{ opacity: 1, x: 0 }}
            exit={{ opacity: 0, x: 56 }}
            transition={{
              x: { duration: 0.26, ease: MOTION_EASE },
              opacity: { duration: 0.18, ease: MOTION_EASE },
            }}
            className={`relative z-10 flex h-full ${widthClassName} flex-col border-l`}
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
              boxShadow: 'var(--shadow-overlay)',
            }}
            aria-label={ariaLabel}
          >
            {children}
          </m.aside>
        </div>
      )}
    </AnimatePresence>
  )
}

interface ModalShellProps {
  open: boolean
  onClose: () => void
  ariaLabel: string
  /** 弹窗对齐方式：`center` 居中弹窗，`top` 偏上命令面板式弹窗。 */
  align?: 'center' | 'top'
  zIndexClassName?: string
  panelClassName?: string
  panelStyle?: CSSProperties
  backdropAriaLabel?: string
  /** 是否在弹窗打开时响应 `Escape` 关闭（默认 `true`）。 */
  closeOnEsc?: boolean
  children: ReactNode
}

/**
 * 统一模态弹窗壳（居中维护/导入/新建弹窗与偏上命令面板共用）：
 * - 基于 `AnimatePresence` 保证首次挂载与重复打开均有柔和的微缩放+位移入场与收束退场；
 * - 内置 `Esc` 键关闭与无障碍对话框语义。
 *
 * # 参数
 * - `open`：是否展示弹窗
 * - `onClose`：关闭回调
 * - `ariaLabel`：无障碍对话框标题
 * - `align`：对齐方式（`'center'` 或 `'top'`）
 * - `zIndexClassName`：可选层级类名（默认 `z-[62]`）
 * - `panelClassName`：面板主体样式类名
 * - `panelStyle`：面板内联样式覆盖
 * - `backdropAriaLabel`：遮罩按钮无障碍标签
 * - `closeOnEsc`：是否开启 Esc 关闭
 * - `children`：弹窗正文
 *
 * # 返回值
 * - `JSX.Element`
 */
export function ModalShell({
  open,
  onClose,
  ariaLabel,
  align = 'center',
  zIndexClassName = 'z-[62]',
  panelClassName = 'w-[520px] max-w-[92vw] overflow-hidden rounded-[14px] border',
  panelStyle,
  backdropAriaLabel,
  closeOnEsc = true,
  children,
}: ModalShellProps) {
  useEscapeDismiss(open, onClose, closeOnEsc)

  const initialY = align === 'top' ? -16 : 18

  return (
    <AnimatePresence>
      {open && (
        <div
          key="modal-shell"
          role="dialog"
          aria-modal="true"
          aria-label={ariaLabel}
          className={`fixed inset-0 ${zIndexClassName} flex justify-center p-4 ${
            align === 'top' ? 'items-start pt-[12vh]' : 'items-center'
          }`}
        >
          <m.button
            type="button"
            onClick={onClose}
            aria-label={backdropAriaLabel ?? `关闭${ariaLabel}遮罩`}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.2, ease: MOTION_EASE }}
            className="fixed inset-0 cursor-default bg-black/45"
          />
          <m.div
            initial={{ opacity: 0, y: initialY, scale: 0.95 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: align === 'top' ? -12 : 12, scale: 0.96 }}
            transition={{
              duration: 0.24,
              ease: MOTION_EASE,
            }}
            className={`relative z-10 ${panelClassName}`}
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
              boxShadow: 'var(--shadow-overlay)',
              ...panelStyle,
            }}
          >
            {children}
          </m.div>
        </div>
      )}
    </AnimatePresence>
  )
}

export type PopoverOrigin =
  'top-right' | 'top-left' | 'bottom-center' | 'bottom-right'

interface PopoverShellProps {
  open: boolean
  onClose: () => void
  ariaLabel: string
  className?: string
  style?: CSSProperties
  /** 弹出方向锚点：上方浮窗向下展开，底栏浮窗向上展开。 */
  origin?: PopoverOrigin
  children: ReactNode
}

const POPOVER_ORIGIN_CONFIG: Record<
  PopoverOrigin,
  { transformOrigin: string; initialY: number }
> = {
  'top-right': { transformOrigin: 'top right', initialY: -10 },
  'top-left': { transformOrigin: 'top left', initialY: -10 },
  'bottom-center': { transformOrigin: 'bottom center', initialY: 10 },
  'bottom-right': { transformOrigin: 'bottom right', initialY: 10 },
}

/**
 * 统一浮层壳（`z-[60]`，带透明外部点击拦截层与按方向锚定的微缩放淡入淡出过渡）。
 *
 * # 参数
 * - `open`：是否展示
 * - `onClose`：关闭回调
 * - `ariaLabel`：无障碍标题
 * - `className`：定位与尺寸类名
 * - `style`：可选附加内联样式（用于按按钮坐标动态锚定位置）
 * - `origin`：缩放锚点与位移方向（默认 `'top-right'`）
 * - `children`：浮层正文
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PopoverShell({
  open,
  onClose,
  ariaLabel,
  className = 'fixed top-14 right-4 w-80',
  style,
  origin = 'top-right',
  children,
}: PopoverShellProps) {
  const { transformOrigin, initialY } = POPOVER_ORIGIN_CONFIG[origin]

  return (
    <AnimatePresence>
      {open && (
        <div key="popover-shell" className="fixed inset-0 z-[60]">
          <button
            type="button"
            onClick={onClose}
            aria-label={`关闭${ariaLabel}`}
            className="fixed inset-0 cursor-default bg-transparent"
          />
          <m.div
            initial={{ opacity: 0, y: initialY, scale: 0.94 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: initialY * 0.7, scale: 0.95 }}
            transition={{ duration: 0.18, ease: MOTION_EASE }}
            className={`${className} z-10 rounded-[10px] border p-3.5`}
            style={{
              transformOrigin,
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
              boxShadow: 'var(--shadow-overlay)',
              ...style,
            }}
            role="dialog"
            aria-label={ariaLabel}
          >
            {children}
          </m.div>
        </div>
      )}
    </AnimatePresence>
  )
}

interface CollapsibleSectionProps {
  open: boolean
  className?: string
  children: ReactNode
}

/**
 * 平滑折叠展开容器（`height: 0 <-> auto` + 透明度柔顺过渡），适用于侧栏分组与提示条显隐。
 *
 * # 参数
 * - `open`：是否展开
 * - `className`：容器附加类名
 * - `children`：折叠正文
 *
 * # 返回值
 * - `JSX.Element`
 */
export function CollapsibleSection({
  open,
  className = '',
  children,
}: CollapsibleSectionProps) {
  return (
    <AnimatePresence initial={false}>
      {open && (
        <m.div
          key="collapsible-content"
          initial={{ height: 0, opacity: 0 }}
          animate={{ height: 'auto', opacity: 1 }}
          exit={{ height: 0, opacity: 0 }}
          transition={{ duration: 0.2, ease: MOTION_EASE }}
          className={`overflow-hidden ${className}`}
        >
          {children}
        </m.div>
      )}
    </AnimatePresence>
  )
}

interface MotionTabIndicatorProps {
  layoutId: string
  className?: string
  style?: CSSProperties
}

/**
 * 共享布局滑动高亮背景（基于 `layoutId` + 克制阻尼弹簧），用于侧栏导航与全站分段 Tab 切换。
 *
 * # 参数
 * - `layoutId`：同一组导航/Tab 共享的唯一标识
 * - `className`：圆角/边框等视觉类名
 * - `style`：自定义底色或阴影
 *
 * # 返回值
 * - `JSX.Element`
 */
export function MotionTabIndicator({
  layoutId,
  className = 'rounded-md',
  style,
}: MotionTabIndicatorProps) {
  return (
    <m.span
      layoutId={layoutId}
      aria-hidden="true"
      transition={MOTION_SPRING_TAB}
      className={`pointer-events-none absolute inset-0 ${className}`}
      style={style}
    />
  )
}

interface PlayingEqualizerProps {
  /** 当前是否处于播放态（暂停时平稳回落定格）。 */
  playing: boolean
  color?: string
  className?: string
}

/**
 * 轻量三柱音频律动指示器（用于曲目列表当前播放行）：
 * - 仅驱动 `scaleY` 合成层动画，零布局重排；
 * - 暂停态平滑定格，减弱动效模式自动静默。
 *
 * # 参数
 * - `playing`：是否播放中
 * - `color`：柱条颜色（默认 `var(--accent-primary)`）
 * - `className`：附加类名
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlayingEqualizer({
  playing,
  color = 'var(--accent-primary)',
  className = '',
}: PlayingEqualizerProps) {
  return (
    <span
      aria-hidden="true"
      className={`inline-flex h-3.5 w-3.5 items-end justify-center gap-[2px] ${className}`}
    >
      <span
        className={`melo-eq-bar h-3 w-[2.5px] rounded-full ${
          playing ? 'melo-eq-bar-1' : 'melo-eq-bar-paused'
        }`}
        style={{ background: color }}
      />
      <span
        className={`melo-eq-bar h-3 w-[2.5px] rounded-full ${
          playing ? 'melo-eq-bar-2' : 'melo-eq-bar-paused'
        }`}
        style={{ background: color }}
      />
      <span
        className={`melo-eq-bar h-3 w-[2.5px] rounded-full ${
          playing ? 'melo-eq-bar-3' : 'melo-eq-bar-paused'
        }`}
        style={{ background: color }}
      />
    </span>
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
        className="pointer-events-none absolute top-1/2 rounded-full border-2 shadow-xs transition-[width,height,transform,opacity,box-shadow] duration-150"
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
      <AnimatePresence>
        {formatTooltip && (dragging || hovered) && (
          <m.div
            key="slider-tooltip"
            initial={{ opacity: 0, y: 4, scale: 0.92 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 3, scale: 0.94 }}
            transition={{
              duration: MOTION_DURATION.instant,
              ease: MOTION_EASE,
            }}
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
          </m.div>
        )}
      </AnimatePresence>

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
