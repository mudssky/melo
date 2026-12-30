import {
  ArrowLeft,
  Check,
  Palette,
  Pencil,
  RotateCcw,
  SlidersHorizontal,
  Sparkles,
  X,
} from 'lucide-react'
import { useEffect, useState } from 'react'
import {
  DrawerShell,
  MotionTabIndicator,
  RangeSlider,
} from '../../components/MotionPrimitives'
import { LyricsTypographySection } from './LyricsTypographySection'
import {
  countSkinOverrides,
  DEFAULT_SPECTRUM_HEIGHT,
  DEFAULT_SPECTRUM_INTENSITY,
  DEFAULT_SPECTRUM_OPACITY,
  getLyricsMotionLabel,
  getPlayerSkinPreset,
  getSpectrumStyleLabel,
  LYRICS_MOTION_OPTIONS,
  PLAYER_SKINS,
  type PlayerSkinId,
  resolveAdaptiveSpectrumHeight,
  SPECTRUM_HEIGHT_MAX,
  SPECTRUM_HEIGHT_MIN,
  SPECTRUM_INTENSITY_MAX,
  SPECTRUM_INTENSITY_MIN,
  SPECTRUM_OPACITY_MAX,
  SPECTRUM_OPACITY_MIN,
  SPECTRUM_STYLE_OPTIONS,
  type SpectrumHeightSetting,
  type SpectrumStyle,
  usePlayerSkinStore,
} from './playerSkinStore'

interface PlayerSkinDrawerProps {
  open: boolean
  onClose: () => void
}

type TopTab = 'skins' | 'global'

const BAR_THUMBNAIL_ITEMS = [
  { id: 'b0', x: 8, h: 12 },
  { id: 'b1', x: 15.6, h: 18 },
  { id: 'b2', x: 23.2, h: 24 },
  { id: 'b3', x: 30.8, h: 15 },
  { id: 'b4', x: 38.4, h: 28 },
  { id: 'b5', x: 46, h: 20 },
  { id: 'b6', x: 53.6, h: 32 },
  { id: 'b7', x: 61.2, h: 24 },
  { id: 'b8', x: 68.8, h: 16 },
  { id: 'b9', x: 76.4, h: 26 },
  { id: 'b10', x: 84, h: 22 },
  { id: 'b11', x: 91.6, h: 14 },
  { id: 'b12', x: 99.2, h: 19 },
  { id: 'b13', x: 106.8, h: 12 },
] as const

const FINE_THUMBNAIL_ITEMS = Array.from({ length: 28 }, (_, i) => {
  const dist = Math.abs(i - 13.5) / 14
  const h = Math.max(4, Math.round((1 - dist * dist) * 28))
  return { id: `f${i}`, x: 6 + i * 3.9, h }
})

function SpectrumThumbnail({ style }: { style: SpectrumStyle }) {
  if (style === 'none') {
    return (
      <span
        className="text-xs font-medium"
        style={{ color: 'var(--text-muted)' }}
      >
        关闭频谱
      </span>
    )
  }
  if (style === 'bars') {
    return (
      <svg viewBox="0 0 120 38" className="h-8 w-full" aria-hidden="true">
        {BAR_THUMBNAIL_ITEMS.map((item) => (
          <rect
            key={item.id}
            x={item.x}
            y={36 - item.h}
            width="4.2"
            height={item.h}
            rx="2"
            fill="var(--accent-primary)"
            opacity={0.35 + (item.h / 34) * 0.55}
          />
        ))}
      </svg>
    )
  }
  if (style === 'wave') {
    return (
      <svg viewBox="0 0 120 38" className="h-8 w-full" aria-hidden="true">
        <path
          d="M4 26 Q 24 8, 46 22 T 88 18 T 116 26"
          fill="none"
          stroke="var(--accent-primary)"
          strokeWidth="2"
          opacity="0.85"
        />
        <path
          d="M4 22 Q 28 32, 54 14 T 94 24 T 116 20"
          fill="none"
          stroke="var(--accent-primary)"
          strokeWidth="1.5"
          opacity="0.4"
        />
      </svg>
    )
  }
  if (style === 'fine-bars') {
    return (
      <svg viewBox="0 0 120 38" className="h-8 w-full" aria-hidden="true">
        {FINE_THUMBNAIL_ITEMS.map((item) => (
          <rect
            key={item.id}
            x={item.x}
            y={36 - item.h}
            width="1.8"
            height={item.h}
            rx="0.9"
            fill="var(--accent-primary)"
            opacity={0.28 + (item.h / 28) * 0.65}
          />
        ))}
      </svg>
    )
  }
  return (
    <svg viewBox="0 0 120 38" className="h-8 w-full" aria-hidden="true">
      <path
        d="M2 36 Q 28 16, 52 24 T 96 14 L 118 36 Z"
        fill="var(--accent-primary)"
        opacity="0.28"
      />
      <path
        d="M2 36 Q 38 6, 66 26 T 118 36 Z"
        fill="var(--accent-primary)"
        opacity="0.48"
      />
    </svg>
  )
}

/** 皮肤卡片内精致微缩舞台示意图，直观呈现每套皮肤布局特征。 */
function SkinMiniStage({
  skinId,
  darkBg,
}: {
  skinId: PlayerSkinId
  darkBg: boolean
}) {
  const lineMuted = darkBg ? 'rgba(255,255,255,0.22)' : 'rgba(24,32,44,0.16)'
  const lineActive = darkBg ? 'rgba(255,255,255,0.88)' : 'var(--accent-primary)'

  if (skinId === 'lyric-cinema') {
    return (
      <div className="flex h-full w-full flex-col items-center justify-center gap-1.5 px-4">
        <span
          className="h-1.5 w-16 rounded-full"
          style={{ background: lineMuted }}
        />
        <span
          className="h-2 w-24 rounded-full"
          style={{ background: 'rgba(186, 214, 255, 0.92)' }}
        />
        <span
          className="h-1.5 w-14 rounded-full"
          style={{ background: lineMuted }}
        />
      </div>
    )
  }

  if (skinId === 'retro-tape') {
    return (
      <div className="flex h-full w-full items-center justify-center gap-3 px-3">
        <div className="flex h-11 w-16 flex-col justify-between rounded-md border border-[#f0a858]/40 bg-[#1c1612]/90 p-1.5 shadow-sm">
          <div className="h-1.5 w-9 rounded-sm bg-[#f3eadc]/80" />
          <div className="flex items-center justify-around">
            <span className="h-3.5 w-3.5 rounded-full border-2 border-[#f0a858]/80 bg-[#2a211c]" />
            <span className="h-3.5 w-3.5 rounded-full border-2 border-[#f0a858]/80 bg-[#2a211c]" />
          </div>
        </div>
        <div className="flex flex-1 flex-col gap-1">
          <span
            className="h-1.5 w-10 rounded-full"
            style={{ background: 'rgba(240,168,88,0.32)' }}
          />
          <span
            className="h-1.5 w-14 rounded-full"
            style={{ background: '#f0a858' }}
          />
          <span
            className="h-1.5 w-8 rounded-full"
            style={{ background: 'rgba(240,168,88,0.28)' }}
          />
        </div>
      </div>
    )
  }

  if (skinId === 'album-aurora') {
    return (
      <div className="flex h-full w-full items-center justify-center gap-3 px-3">
        <div
          className="h-12 w-12 shrink-0 rounded-lg border shadow-sm"
          style={{
            background:
              'linear-gradient(135deg, var(--accent-primary) 0%, rgba(168,85,247,0.75) 100%)',
            borderColor: darkBg
              ? 'rgba(255,255,255,0.22)'
              : 'rgba(255,255,255,0.85)',
          }}
        />
        <div className="flex flex-1 flex-col gap-1.5">
          <span
            className="h-1.5 w-12 rounded-full"
            style={{ background: lineMuted }}
          />
          <span
            className="h-1.5 w-16 rounded-full"
            style={{ background: lineActive }}
          />
          <span
            className="h-1.5 w-10 rounded-full"
            style={{ background: lineMuted }}
          />
        </div>
      </div>
    )
  }

  // classic-vinyl
  return (
    <div className="flex h-full w-full items-center justify-center gap-3 px-3">
      <div
        className="relative flex h-12 w-12 shrink-0 items-center justify-center rounded-xl border shadow-sm"
        style={{
          background: darkBg ? 'rgba(24,28,36,0.86)' : 'rgba(255,255,255,0.88)',
          borderColor: darkBg
            ? 'rgba(255,255,255,0.16)'
            : 'rgba(255,255,255,0.95)',
        }}
      >
        <div
          className="flex h-9 w-9 items-center justify-center rounded-full"
          style={{
            background: 'radial-gradient(circle, #334155 0%, #111827 72%)',
          }}
        >
          <span
            className="h-4 w-4 rounded-full"
            style={{ background: 'var(--accent-primary)' }}
          />
        </div>
        <span
          aria-hidden="true"
          className="absolute top-1.5 right-1 h-4 w-0.5 rotate-12 rounded-full bg-slate-400"
        />
      </div>
      <div className="flex flex-1 flex-col gap-1.5">
        <span
          className="h-1.5 w-12 rounded-full"
          style={{ background: lineMuted }}
        />
        <span
          className="h-1.5 w-16 rounded-full"
          style={{ background: lineActive }}
        />
        <span
          className="h-1.5 w-10 rounded-full"
          style={{ background: lineMuted }}
        />
      </div>
    </div>
  )
}

/**
 * 沉浸播放页外观抽屉（顶部双 Tab + 全局默认 / 单皮肤按需覆写）：
 * - 顶部固定双 Tab：`皮肤`（纯净画廊，任意扩充皮肤数量不挤占通用设置）｜ `全局表现`（跨全皮肤共享默认歌词动效、模糊度与频谱）；
 * - 每款皮肤卡片右下角均提供小铅笔按钮进入二级「定制」页：可配置皮肤调整背景与版式，全部皮肤均支持对歌词动效、模糊度与频谱按需覆写或一键恢复跟随全局。
 */
interface SpectrumTuningSlidersProps {
  /** 控件标签前缀（如「全局」或皮肤名），用于无障碍标签区分。 */
  scopeLabel: string
  height: SpectrumHeightSetting
  intensity: number
  opacity: number
  heightOverridden?: boolean
  intensityOverridden?: boolean
  opacityOverridden?: boolean
  showInheritanceTag?: boolean
  onChangeHeight: (val: SpectrumHeightSetting) => void
  onChangeIntensity: (val: number) => void
  onChangeOpacity: (val: number) => void
  onResetHeight?: () => void
  onResetIntensity?: () => void
  onResetOpacity?: () => void
  onResetAll?: () => void
}

/**
 * 频谱表现力微调滑块组（高度自适应/固定像素 / 跳动幅度 / 视觉透明度）：
 * - 在「全局表现」页调节跨皮肤默认基线并支持一键恢复默认（自适应高度 + 100% 幅度 + 70% 透明度）；
 * - 在「单皮肤定制」页支持逐项独立覆写与单项恢复跟随全局。
 */
function SpectrumTuningSliders({
  scopeLabel,
  height,
  intensity,
  opacity,
  heightOverridden = false,
  intensityOverridden = false,
  opacityOverridden = false,
  showInheritanceTag = false,
  onChangeHeight,
  onChangeIntensity,
  onChangeOpacity,
  onResetHeight,
  onResetIntensity,
  onResetOpacity,
  onResetAll,
}: SpectrumTuningSlidersProps) {
  const [viewportH, setViewportH] = useState(() =>
    typeof window !== 'undefined' ? window.innerHeight : 900,
  )

  useEffect(() => {
    if (typeof window === 'undefined') return
    const handleResize = () => setViewportH(window.innerHeight)
    window.addEventListener('resize', handleResize)
    return () => window.removeEventListener('resize', handleResize)
  }, [])

  const isAdaptiveHeight = height === 'auto'
  const adaptivePx = resolveAdaptiveSpectrumHeight(viewportH)
  const sliderHeightValue = isAdaptiveHeight ? adaptivePx : height

  const isCustomDefault =
    height !== DEFAULT_SPECTRUM_HEIGHT ||
    intensity !== DEFAULT_SPECTRUM_INTENSITY ||
    opacity !== DEFAULT_SPECTRUM_OPACITY

  return (
    <div
      className="mt-3 space-y-3 rounded-xl border p-3"
      style={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <span
          className="text-[11px] font-semibold"
          style={{ color: 'var(--text-secondary)' }}
        >
          频谱幅度与氛围微调
        </span>
        {onResetAll && isCustomDefault && (
          <button
            type="button"
            onClick={onResetAll}
            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
            style={{ color: 'var(--accent-primary)' }}
          >
            <RotateCcw className="h-3 w-3" />
            <span>恢复默认</span>
          </button>
        )}
      </div>

      {/* 1. 频谱高度（默认自适应 clamp(88px, 16dvh, 188px)，拖动滑块无缝切手动固定像素 36..=280px） */}
      <div>
        <div className="mb-1 flex items-center justify-between gap-2 text-[11px]">
          <div className="flex items-center gap-1.5">
            <span style={{ color: 'var(--text-secondary)' }}>高度</span>
            <button
              type="button"
              aria-pressed={isAdaptiveHeight}
              onClick={() => onChangeHeight('auto')}
              title="按当前窗口高度自动缩放（88–188 px）"
              className="rounded-full border px-1.5 py-0.5 text-[10px] font-medium transition"
              style={{
                background: isAdaptiveHeight
                  ? 'var(--accent-soft)'
                  : 'transparent',
                borderColor: isAdaptiveHeight
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: isAdaptiveHeight
                  ? 'var(--accent-primary)'
                  : 'var(--text-muted)',
              }}
            >
              自适应
            </button>
          </div>
          <div className="flex items-center gap-2">
            <span
              className="font-mono-num"
              style={{ color: 'var(--text-muted)' }}
            >
              {isAdaptiveHeight ? `自适应 · ${adaptivePx} px` : `${height} px`}
              {showInheritanceTag && !heightOverridden ? ' · 全局' : ''}
            </span>
            {heightOverridden && onResetHeight && (
              <button
                type="button"
                onClick={onResetHeight}
                className="rounded px-1 py-0.5 text-[10px] font-medium transition hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--accent-primary)' }}
              >
                恢复跟随全局
              </button>
            )}
          </div>
        </div>
        <div
          className="flex items-center gap-2.5 rounded-lg border px-2.5 py-1.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: heightOverridden
              ? 'var(--accent-primary)'
              : 'var(--border-subtle)',
          }}
        >
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            低矮
          </span>
          <RangeSlider
            value={sliderHeightValue}
            min={SPECTRUM_HEIGHT_MIN}
            max={SPECTRUM_HEIGHT_MAX}
            step={4}
            onChange={(val) => onChangeHeight(val)}
            formatTooltip={(v) => `${v} px`}
            ariaLabel={`${scopeLabel}频谱高度`}
            className="flex-1"
          />
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            氛围
          </span>
        </div>
      </div>

      {/* 2. 跳动幅度（灵敏度） */}
      <div>
        <div className="mb-1 flex items-center justify-between gap-2 text-[11px]">
          <span style={{ color: 'var(--text-secondary)' }}>跳动幅度</span>
          <div className="flex items-center gap-2">
            <span
              className="font-mono-num"
              style={{ color: 'var(--text-muted)' }}
            >
              {Math.round(intensity * 100)}%
              {showInheritanceTag && !intensityOverridden ? ' · 全局' : ''}
            </span>
            {intensityOverridden && onResetIntensity && (
              <button
                type="button"
                onClick={onResetIntensity}
                className="rounded px-1 py-0.5 text-[10px] font-medium transition hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--accent-primary)' }}
              >
                恢复跟随全局
              </button>
            )}
          </div>
        </div>
        <div
          className="flex items-center gap-2.5 rounded-lg border px-2.5 py-1.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: intensityOverridden
              ? 'var(--accent-primary)'
              : 'var(--border-subtle)',
          }}
        >
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            柔和
          </span>
          <RangeSlider
            value={intensity}
            min={SPECTRUM_INTENSITY_MIN}
            max={SPECTRUM_INTENSITY_MAX}
            step={0.05}
            onChange={onChangeIntensity}
            formatTooltip={(v) => `${Math.round(v * 100)}%`}
            ariaLabel={`${scopeLabel}频谱跳动幅度`}
            className="flex-1"
          />
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            强烈
          </span>
        </div>
      </div>

      {/* 3. 视觉透明度 */}
      <div>
        <div className="mb-1 flex items-center justify-between gap-2 text-[11px]">
          <span style={{ color: 'var(--text-secondary)' }}>视觉透明度</span>
          <div className="flex items-center gap-2">
            <span
              className="font-mono-num"
              style={{ color: 'var(--text-muted)' }}
            >
              {Math.round(opacity * 100)}%
              {showInheritanceTag && !opacityOverridden ? ' · 全局' : ''}
            </span>
            {opacityOverridden && onResetOpacity && (
              <button
                type="button"
                onClick={onResetOpacity}
                className="rounded px-1 py-0.5 text-[10px] font-medium transition hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--accent-primary)' }}
              >
                恢复跟随全局
              </button>
            )}
          </div>
        </div>
        <div
          className="flex items-center gap-2.5 rounded-lg border px-2.5 py-1.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: opacityOverridden
              ? 'var(--accent-primary)'
              : 'var(--border-subtle)',
          }}
        >
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            浅淡
          </span>
          <RangeSlider
            value={opacity}
            min={SPECTRUM_OPACITY_MIN}
            max={SPECTRUM_OPACITY_MAX}
            step={0.05}
            onChange={onChangeOpacity}
            formatTooltip={(v) => `${Math.round(v * 100)}%`}
            ariaLabel={`${scopeLabel}频谱透明度`}
            className="flex-1"
          />
          <span
            className="shrink-0 text-[10px]"
            style={{ color: 'var(--text-muted)' }}
          >
            饱满
          </span>
        </div>
      </div>
    </div>
  )
}

export function PlayerSkinDrawer({ open, onClose }: PlayerSkinDrawerProps) {
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const skinConfigs = usePlayerSkinStore((s) => s.skinConfigs)
  const globalLyricsMotion = usePlayerSkinStore((s) => s.globalLyricsMotion)
  const globalLyricsBlur = usePlayerSkinStore((s) => s.globalLyricsBlur)
  const globalLyricsFont = usePlayerSkinStore((s) => s.globalLyricsFont)
  const globalLyricsFontWeight = usePlayerSkinStore(
    (s) => s.globalLyricsFontWeight,
  )
  const globalLyricsFontSize = usePlayerSkinStore((s) => s.globalLyricsFontSize)
  const globalSpectrumStyle = usePlayerSkinStore((s) => s.globalSpectrumStyle)
  const globalSpectrumHeight = usePlayerSkinStore((s) => s.globalSpectrumHeight)
  const globalSpectrumIntensity = usePlayerSkinStore(
    (s) => s.globalSpectrumIntensity,
  )
  const globalSpectrumOpacity = usePlayerSkinStore(
    (s) => s.globalSpectrumOpacity,
  )

  const setSkinId = usePlayerSkinStore((s) => s.setSkinId)
  const updateSkinAppearance = usePlayerSkinStore((s) => s.updateSkinAppearance)
  const resetSkinConfig = usePlayerSkinStore((s) => s.resetSkinConfig)
  const setLyricsMotion = usePlayerSkinStore((s) => s.setLyricsMotion)
  const setLyricsBlur = usePlayerSkinStore((s) => s.setLyricsBlur)
  const setLyricsFont = usePlayerSkinStore((s) => s.setLyricsFont)
  const setLyricsFontWeight = usePlayerSkinStore((s) => s.setLyricsFontWeight)
  const setLyricsFontSize = usePlayerSkinStore((s) => s.setLyricsFontSize)
  const setSpectrumStyle = usePlayerSkinStore((s) => s.setSpectrumStyle)
  const setSpectrumHeight = usePlayerSkinStore((s) => s.setSpectrumHeight)
  const setSpectrumIntensity = usePlayerSkinStore((s) => s.setSpectrumIntensity)
  const setSpectrumOpacity = usePlayerSkinStore((s) => s.setSpectrumOpacity)
  const resetGlobalSpectrumTuning = usePlayerSkinStore(
    (s) => s.resetGlobalSpectrumTuning,
  )

  const [activeTab, setActiveTab] = useState<TopTab>('skins')
  const [editingSkinId, setEditingSkinId] = useState<PlayerSkinId | null>(null)

  const handleClose = () => {
    setEditingSkinId(null)
    onClose()
  }

  const editingSkin = editingSkinId ? getPlayerSkinPreset(editingSkinId) : null
  const editingConfig = editingSkinId
    ? (skinConfigs[editingSkinId] ??
      getPlayerSkinPreset(editingSkinId).defaultAppearance)
    : null

  return (
    <DrawerShell
      open={open}
      onClose={handleClose}
      ariaLabel="播放页换肤与外观设置"
      widthClassName="w-[400px] max-w-[94vw]"
    >
      {/* 顶栏：一级双 Tab 页 vs 二级单皮肤定制页 */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-3.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {editingSkinId && editingSkin ? (
          <div className="flex min-w-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setEditingSkinId(null)}
              aria-label="返回皮肤画廊"
              className="melo-pressable inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-secondary)' }}
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
            <div className="min-w-0">
              <h3 className="truncate text-sm font-semibold">
                定制 · {editingSkin.name}
              </h3>
              <p
                className="mt-0.5 truncate text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                仅对当前皮肤生效，未覆写项自动跟随全局
              </p>
            </div>
          </div>
        ) : (
          <div>
            <h3 className="text-sm font-semibold">播放页外观</h3>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              切换皮肤或调整全局歌词与频谱表现，实时预览
            </p>
          </div>
        )}

        <div className="flex shrink-0 items-center gap-1">
          {editingSkinId && (
            <button
              type="button"
              onClick={() => resetSkinConfig(editingSkinId)}
              title="恢复该皮肤默认外观并清除全部覆写"
              className="melo-pressable inline-flex items-center gap-1 rounded-md px-2 py-1 text-[11px] transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-muted)' }}
            >
              <RotateCcw className="h-3 w-3" />
              <span>重置</span>
            </button>
          )}
          <button
            type="button"
            onClick={handleClose}
            aria-label="关闭播放页换肤面板"
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 一级视图顶部固定双 Tab（皮肤画廊无论增长多少，都不会把全局表现挤到底部） */}
      {!editingSkinId && (
        <div
          className="shrink-0 border-b px-4 py-2.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div
            role="tablist"
            aria-label="播放页外观分区"
            className="grid grid-cols-2 gap-1 rounded-lg border p-0.5"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'skins'}
              onClick={() => setActiveTab('skins')}
              className="relative inline-flex h-8 items-center justify-center gap-1.5 rounded-md text-xs font-medium transition-colors"
              style={{
                color:
                  activeTab === 'skins'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              {activeTab === 'skins' && (
                <MotionTabIndicator
                  layoutId="player-skin-drawer-tab"
                  className="rounded-md"
                  style={{
                    background: 'var(--bg-surface)',
                    boxShadow: '0 1px 2px rgba(15, 23, 42, 0.08)',
                  }}
                />
              )}
              <Palette className="relative z-10 h-3.5 w-3.5" />
              <span className="relative z-10">皮肤</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={activeTab === 'global'}
              onClick={() => setActiveTab('global')}
              className="relative inline-flex h-8 items-center justify-center gap-1.5 rounded-md text-xs font-medium transition-colors"
              style={{
                color:
                  activeTab === 'global'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              {activeTab === 'global' && (
                <MotionTabIndicator
                  layoutId="player-skin-drawer-tab"
                  className="rounded-md"
                  style={{
                    background: 'var(--bg-surface)',
                    boxShadow: '0 1px 2px rgba(15, 23, 42, 0.08)',
                  }}
                />
              )}
              <SlidersHorizontal className="relative z-10 h-3.5 w-3.5" />
              <span className="relative z-10">全局表现</span>
            </button>
          </div>
        </div>
      )}

      {/* 主体滚动区 */}
      <div className="flex-1 overflow-y-auto p-4">
        {/* 一级 Tab 1：纯净皮肤画廊 */}
        {!editingSkinId && activeTab === 'skins' && (
          <div className="grid grid-cols-2 gap-3">
            {PLAYER_SKINS.map((skin) => {
              const selected = skin.id === skinId
              const savedConfig = skinConfigs[skin.id] ?? skin.defaultAppearance
              const overrideCount = countSkinOverrides(savedConfig)
              const isDarkPreview =
                !skin.configurable || savedConfig.bgTone === 'dark'
              const previewBg =
                skin.configurable && savedConfig.bgTone === 'dark'
                  ? 'linear-gradient(135deg, #101d35 0%, #261938 55%, #0e131b 100%)'
                  : skin.previewGradient

              return (
                <div
                  key={skin.id}
                  className="melo-card-lift group relative flex flex-col overflow-hidden rounded-xl border"
                  style={{
                    borderColor: selected
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    background: 'var(--bg-surface)',
                  }}
                >
                  <button
                    type="button"
                    onClick={() => setSkinId(skin.id)}
                    aria-pressed={selected}
                    className="flex flex-1 flex-col text-left outline-none"
                  >
                    <div
                      className="relative h-24 w-full overflow-hidden"
                      style={{ background: previewBg }}
                    >
                      <SkinMiniStage skinId={skin.id} darkBg={isDarkPreview} />

                      {overrideCount > 0 && (
                        <span
                          className="absolute top-2 left-2 rounded-full px-1.5 py-0.5 text-[9.5px] font-medium backdrop-blur-sm"
                          style={{
                            background: isDarkPreview
                              ? 'rgba(15, 23, 42, 0.72)'
                              : 'rgba(255, 255, 255, 0.85)',
                            color: 'var(--accent-primary)',
                          }}
                        >
                          专属 · {overrideCount}
                        </span>
                      )}

                      {selected && (
                        <span
                          className="absolute top-2 right-2 flex h-5 w-5 items-center justify-center rounded-full text-white shadow-sm"
                          style={{ background: 'var(--accent-primary)' }}
                        >
                          <Check className="h-3 w-3" />
                        </span>
                      )}
                    </div>

                    <div className="p-2.5">
                      <div className="flex items-center justify-between gap-1">
                        <span className="truncate text-xs font-semibold">
                          {skin.name}
                        </span>
                        {skin.configurable && (
                          <span
                            className="shrink-0 text-[10px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {savedConfig.bgTone === 'dark' ? '深色' : '浅色'}
                          </span>
                        )}
                      </div>
                      <div
                        className="mt-0.5 line-clamp-2 text-[10.5px] leading-relaxed"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {skin.tagline}
                      </div>
                    </div>
                  </button>

                  {/* 全部皮肤统一在预览区右下角提供小铅笔定制按钮 */}
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation()
                      setSkinId(skin.id)
                      setEditingSkinId(skin.id)
                    }}
                    title={`定制「${skin.name}」外观与专属覆写`}
                    aria-label={`定制 ${skin.name}`}
                    className="melo-pressable absolute top-[62px] right-2 flex h-6 w-6 items-center justify-center rounded-full border shadow-sm backdrop-blur-md transition hover:scale-105 hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                    style={{
                      background: isDarkPreview
                        ? 'rgba(15, 23, 42, 0.72)'
                        : 'rgba(255, 255, 255, 0.85)',
                      borderColor:
                        overrideCount > 0
                          ? 'var(--accent-primary)'
                          : isDarkPreview
                            ? 'rgba(255, 255, 255, 0.2)'
                            : 'rgba(15, 23, 42, 0.12)',
                      color:
                        overrideCount > 0
                          ? 'var(--accent-primary)'
                          : isDarkPreview
                            ? '#f8fafc'
                            : '#334155',
                    }}
                  >
                    <Pencil className="h-3 w-3" />
                  </button>
                </div>
              )
            })}
          </div>
        )}

        {/* 一级 Tab 2：全局默认表现（跨全部未覆写皮肤共享） */}
        {!editingSkinId && activeTab === 'global' && (
          <div className="space-y-5">
            <div
              className="flex items-start gap-2 rounded-xl border px-3 py-2.5 text-[11px] leading-relaxed"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <Sparkles
                className="mt-0.5 h-3.5 w-3.5 shrink-0"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>
                此处为全部皮肤共享的默认表现；如需为某套皮肤单独搭配歌词或频谱，可在「皮肤」页点卡片右下角铅笔覆写。
              </span>
            </div>

            {/* 全局歌词动效 */}
            <div>
              <div
                className="mb-2 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                歌词动效
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {LYRICS_MOTION_OPTIONS.map((opt) => {
                  const selected = globalLyricsMotion === opt.id
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setLyricsMotion(opt.id)}
                      className="rounded-xl border p-3 text-left transition"
                      style={{
                        borderColor: selected
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                        background: selected
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                      }}
                    >
                      <div
                        className="text-xs font-semibold"
                        style={{
                          color: selected
                            ? 'var(--accent-primary)'
                            : 'var(--text-primary)',
                        }}
                      >
                        {opt.label}
                      </div>
                      <div
                        className="mt-0.5 text-[10.5px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {opt.hint}
                      </div>
                    </button>
                  )
                })}
              </div>
            </div>

            {/* 全局歌词模糊程度 */}
            <div>
              <div className="mb-1.5 flex items-center justify-between text-xs">
                <span
                  className="font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  歌词模糊程度
                </span>
                <span
                  className="font-mono-num text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {globalLyricsBlur.toFixed(1)} px
                </span>
              </div>
              <div
                className="flex items-center gap-3 rounded-xl border px-3.5 py-2.5"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <span
                  className="shrink-0 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  清晰
                </span>
                <RangeSlider
                  value={globalLyricsBlur}
                  min={0}
                  max={4}
                  step={0.2}
                  onChange={setLyricsBlur}
                  formatTooltip={(v) => `${v.toFixed(1)} px`}
                  ariaLabel="全局歌词模糊程度"
                  className="flex-1"
                />
                <span
                  className="shrink-0 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  模糊
                </span>
              </div>
            </div>

            {/* 全局歌词字体、字重与基准字号 */}
            <LyricsTypographySection
              scopeLabel="全局"
              font={globalLyricsFont}
              fontWeight={globalLyricsFontWeight}
              fontSize={globalLyricsFontSize}
              onChangeFont={setLyricsFont}
              onChangeWeight={setLyricsFontWeight}
              onChangeSize={setLyricsFontSize}
            />

            {/* 全局音频频谱 */}
            <div>
              <div
                className="mb-2 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                音频频谱
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {SPECTRUM_STYLE_OPTIONS.map((opt) => {
                  const selected = globalSpectrumStyle === opt.id
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() => setSpectrumStyle(opt.id)}
                      className="flex flex-col items-center justify-between gap-1.5 rounded-xl border p-2.5 transition"
                      style={{
                        borderColor: selected
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                        background: selected
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                      }}
                    >
                      <div className="flex h-9 w-full items-center justify-center">
                        <SpectrumThumbnail style={opt.id} />
                      </div>
                      <span
                        className="text-[11px] font-medium"
                        style={{
                          color: selected
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        {opt.label}
                      </span>
                    </button>
                  )
                })}
              </div>
              {globalSpectrumStyle !== 'none' && (
                <SpectrumTuningSliders
                  scopeLabel="全局"
                  height={globalSpectrumHeight}
                  intensity={globalSpectrumIntensity}
                  opacity={globalSpectrumOpacity}
                  onChangeHeight={setSpectrumHeight}
                  onChangeIntensity={setSpectrumIntensity}
                  onChangeOpacity={setSpectrumOpacity}
                  onResetAll={resetGlobalSpectrumTuning}
                />
              )}
            </div>
          </div>
        )}

        {/* 二级页：单皮肤专属定制（固有外观 + 按需覆写全局歌词/频谱） */}
        {editingSkinId && editingSkin && editingConfig && (
          <div className="space-y-5">
            {editingSkin.configurable ? (
              <>
                {/* 皮肤固有：背景颜色 */}
                <div className="space-y-2.5">
                  <div className="flex items-center justify-between">
                    <span
                      className="text-xs font-semibold"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      背景颜色
                    </span>
                    <label className="flex cursor-pointer items-center gap-2 text-[11.5px]">
                      <span style={{ color: 'var(--text-muted)' }}>
                        背景跟随主题色
                      </span>
                      <input
                        type="checkbox"
                        checked={editingConfig.followAppTheme}
                        onChange={(e) =>
                          updateSkinAppearance(editingSkinId, {
                            followAppTheme: e.target.checked,
                          })
                        }
                        className="h-4 w-4 accent-[var(--accent-primary)]"
                      />
                    </label>
                  </div>

                  {!editingConfig.followAppTheme && (
                    <div className="grid grid-cols-2 gap-2.5">
                      {(
                        [
                          [
                            'light',
                            '浅色柔光',
                            'linear-gradient(135deg, #f5e6ff 0%, #e5f3ff 52%, #e6faf5 100%)',
                          ],
                          [
                            'dark',
                            '深色沉浸',
                            'linear-gradient(135deg, #101d35 0%, #2a1834 55%, #0e131b 100%)',
                          ],
                        ] as const
                      ).map(([tone, label, bg]) => {
                        const selected = editingConfig.bgTone === tone
                        return (
                          <button
                            key={tone}
                            type="button"
                            onClick={() =>
                              updateSkinAppearance(editingSkinId, {
                                bgTone: tone,
                              })
                            }
                            className="flex items-center gap-2.5 rounded-xl border p-2.5 text-left transition"
                            style={{
                              borderColor: selected
                                ? 'var(--accent-primary)'
                                : 'var(--border-subtle)',
                              background: selected
                                ? 'var(--accent-soft)'
                                : 'var(--bg-elevated)',
                            }}
                          >
                            <span
                              className="block h-9 w-9 shrink-0 rounded-lg border"
                              style={{
                                background: bg,
                                borderColor: 'var(--border-subtle)',
                              }}
                            />
                            <span
                              className="text-xs font-medium"
                              style={{
                                color: selected
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-primary)',
                              }}
                            >
                              {label}
                            </span>
                          </button>
                        )
                      })}
                    </div>
                  )}
                </div>

                {/* 皮肤固有：封面和歌词版式 */}
                <div>
                  <div
                    className="mb-2 text-xs font-semibold"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    封面和歌词版式
                  </div>
                  <div className="grid grid-cols-2 gap-2.5">
                    {(
                      [
                        ['left', '歌词居左'],
                        ['center', '歌词居中'],
                      ] as const
                    ).map(([align, label]) => {
                      const selected = editingConfig.lyricsAlign === align
                      return (
                        <button
                          key={align}
                          type="button"
                          onClick={() =>
                            updateSkinAppearance(editingSkinId, {
                              lyricsAlign: align,
                            })
                          }
                          className="relative flex flex-col gap-1.5 rounded-xl border p-2.5 text-left transition"
                          style={{
                            borderColor: selected
                              ? 'var(--accent-primary)'
                              : 'var(--border-subtle)',
                            background: selected
                              ? 'var(--accent-soft)'
                              : 'var(--bg-elevated)',
                          }}
                        >
                          <div className="flex items-center gap-2">
                            <span className="h-7 w-7 shrink-0 rounded-full bg-black/15" />
                            <div
                              className={`flex flex-1 flex-col gap-1 ${
                                align === 'center'
                                  ? 'items-center'
                                  : 'items-start'
                              }`}
                            >
                              <span className="h-1.5 w-14 rounded bg-black/30 dark:bg-white/40" />
                              <span className="h-1.5 w-10 rounded bg-black/15 dark:bg-white/20" />
                              <span className="h-1.5 w-12 rounded bg-black/15 dark:bg-white/20" />
                            </div>
                          </div>
                          <span
                            className="text-[11px] font-medium"
                            style={{
                              color: selected
                                ? 'var(--accent-primary)'
                                : 'var(--text-secondary)',
                            }}
                          >
                            {label}
                          </span>
                        </button>
                      )
                    })}
                  </div>
                </div>
              </>
            ) : (
              <div
                className="flex items-start gap-2 rounded-xl border px-3 py-2.5 text-[11px] leading-relaxed"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Sparkles
                  className="mt-0.5 h-3.5 w-3.5 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>
                  「{editingSkin.name}
                  」采用专属暗色舞台版式；下方仍可为它单独覆写歌词动效、字体排版、模糊度与音频频谱。
                </span>
              </div>
            )}

            {/* 单皮肤按需覆写区：歌词动效 */}
            <div
              className="border-t pt-4"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <div className="mb-2 flex items-center justify-between gap-2">
                <span
                  className="text-xs font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  歌词动效
                </span>
                {editingConfig.lyricsMotion != null ? (
                  <button
                    type="button"
                    onClick={() =>
                      updateSkinAppearance(editingSkinId, {
                        lyricsMotion: null,
                      })
                    }
                    className="rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    恢复跟随全局
                  </button>
                ) : (
                  <span
                    className="text-[10.5px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    跟随全局（{getLyricsMotionLabel(globalLyricsMotion)}）
                  </span>
                )}
              </div>
              <div className="grid grid-cols-2 gap-2">
                {LYRICS_MOTION_OPTIONS.map((opt) => {
                  const isOverridden = editingConfig.lyricsMotion === opt.id
                  const isInheritedActive =
                    editingConfig.lyricsMotion == null &&
                    globalLyricsMotion === opt.id
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() =>
                        updateSkinAppearance(editingSkinId, {
                          lyricsMotion: opt.id,
                        })
                      }
                      className="rounded-xl border p-2.5 text-left transition"
                      style={{
                        borderColor: isOverridden
                          ? 'var(--accent-primary)'
                          : isInheritedActive
                            ? 'var(--border-strong)'
                            : 'var(--border-subtle)',
                        borderStyle: isInheritedActive ? 'dashed' : 'solid',
                        background: isOverridden
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-1">
                        <span
                          className="text-xs font-semibold"
                          style={{
                            color: isOverridden
                              ? 'var(--accent-primary)'
                              : 'var(--text-primary)',
                          }}
                        >
                          {opt.label}
                        </span>
                        {isInheritedActive && (
                          <span
                            className="text-[9.5px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            全局
                          </span>
                        )}
                      </div>
                      <div
                        className="mt-0.5 text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {opt.hint}
                      </div>
                    </button>
                  )
                })}
              </div>
            </div>

            {/* 单皮肤按需覆写区：歌词模糊程度 */}
            <div>
              <div className="mb-1.5 flex items-center justify-between gap-2 text-xs">
                <span
                  className="font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  歌词模糊程度
                </span>
                <div className="flex items-center gap-2">
                  <span
                    className="font-mono-num text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {(editingConfig.lyricsBlur ?? globalLyricsBlur).toFixed(1)}{' '}
                    px
                    {editingConfig.lyricsBlur == null ? ' · 全局' : ''}
                  </span>
                  {editingConfig.lyricsBlur != null && (
                    <button
                      type="button"
                      onClick={() =>
                        updateSkinAppearance(editingSkinId, {
                          lyricsBlur: null,
                        })
                      }
                      className="rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--accent-primary)' }}
                    >
                      恢复跟随全局
                    </button>
                  )}
                </div>
              </div>
              <div
                className="flex items-center gap-3 rounded-xl border px-3.5 py-2.5"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor:
                    editingConfig.lyricsBlur != null
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                }}
              >
                <span
                  className="shrink-0 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  清晰
                </span>
                <RangeSlider
                  value={editingConfig.lyricsBlur ?? globalLyricsBlur}
                  min={0}
                  max={4}
                  step={0.2}
                  onChange={(val) =>
                    updateSkinAppearance(editingSkinId, { lyricsBlur: val })
                  }
                  formatTooltip={(v) => `${v.toFixed(1)} px`}
                  ariaLabel={`${editingSkin.name} 歌词模糊程度`}
                  className="flex-1"
                />
                <span
                  className="shrink-0 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  模糊
                </span>
              </div>
            </div>

            {/* 单皮肤按需覆写区：歌词字体、字重与基准字号 */}
            <LyricsTypographySection
              scopeLabel={`${editingSkin.name} `}
              font={editingConfig.lyricsFontOverride ?? globalLyricsFont}
              fontWeight={
                editingConfig.lyricsFontWeight ?? globalLyricsFontWeight
              }
              fontSize={editingConfig.lyricsFontSize ?? globalLyricsFontSize}
              fontOverridden={editingConfig.lyricsFontOverride != null}
              weightOverridden={editingConfig.lyricsFontWeight != null}
              sizeOverridden={editingConfig.lyricsFontSize != null}
              showInheritanceTag
              globalFontFallback={globalLyricsFont}
              allowManageLibrary={false}
              onChangeFont={(nextFont) =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontOverride: nextFont,
                })
              }
              onChangeWeight={(nextWeight) =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontWeight: nextWeight,
                })
              }
              onChangeSize={(nextSize) =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontSize: nextSize,
                })
              }
              onResetFont={() =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontOverride: null,
                })
              }
              onResetWeight={() =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontWeight: null,
                })
              }
              onResetSize={() =>
                updateSkinAppearance(editingSkinId, {
                  lyricsFontSize: null,
                })
              }
            />

            {/* 单皮肤按需覆写区：音频频谱 */}
            <div>
              <div className="mb-2 flex items-center justify-between gap-2">
                <span
                  className="text-xs font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  音频频谱
                </span>
                {editingConfig.spectrumStyle != null ? (
                  <button
                    type="button"
                    onClick={() =>
                      updateSkinAppearance(editingSkinId, {
                        spectrumStyle: null,
                      })
                    }
                    className="rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    恢复跟随全局
                  </button>
                ) : (
                  <span
                    className="text-[10.5px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    跟随全局（{getSpectrumStyleLabel(globalSpectrumStyle)}）
                  </span>
                )}
              </div>
              <div className="grid grid-cols-2 gap-2">
                {SPECTRUM_STYLE_OPTIONS.map((opt) => {
                  const isOverridden = editingConfig.spectrumStyle === opt.id
                  const isInheritedActive =
                    editingConfig.spectrumStyle == null &&
                    globalSpectrumStyle === opt.id
                  return (
                    <button
                      key={opt.id}
                      type="button"
                      onClick={() =>
                        updateSkinAppearance(editingSkinId, {
                          spectrumStyle: opt.id,
                        })
                      }
                      className="flex flex-col items-center justify-between gap-1 rounded-xl border p-2.5 transition"
                      style={{
                        borderColor: isOverridden
                          ? 'var(--accent-primary)'
                          : isInheritedActive
                            ? 'var(--border-strong)'
                            : 'var(--border-subtle)',
                        borderStyle: isInheritedActive ? 'dashed' : 'solid',
                        background: isOverridden
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                      }}
                    >
                      <div className="flex h-8 w-full items-center justify-center">
                        <SpectrumThumbnail style={opt.id} />
                      </div>
                      <span
                        className="text-[11px] font-medium"
                        style={{
                          color: isOverridden
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        {opt.label}
                        {isInheritedActive ? '（全局）' : ''}
                      </span>
                    </button>
                  )
                })}
              </div>
              {(editingConfig.spectrumStyle ?? globalSpectrumStyle) !==
                'none' && (
                <SpectrumTuningSliders
                  scopeLabel={`${editingSkin.name} `}
                  height={editingConfig.spectrumHeight ?? globalSpectrumHeight}
                  intensity={
                    editingConfig.spectrumIntensity ?? globalSpectrumIntensity
                  }
                  opacity={
                    editingConfig.spectrumOpacity ?? globalSpectrumOpacity
                  }
                  heightOverridden={editingConfig.spectrumHeight != null}
                  intensityOverridden={editingConfig.spectrumIntensity != null}
                  opacityOverridden={editingConfig.spectrumOpacity != null}
                  showInheritanceTag
                  onChangeHeight={(val) =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumHeight: val,
                    })
                  }
                  onChangeIntensity={(val) =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumIntensity: val,
                    })
                  }
                  onChangeOpacity={(val) =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumOpacity: val,
                    })
                  }
                  onResetHeight={() =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumHeight: null,
                    })
                  }
                  onResetIntensity={() =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumIntensity: null,
                    })
                  }
                  onResetOpacity={() =>
                    updateSkinAppearance(editingSkinId, {
                      spectrumOpacity: null,
                    })
                  }
                />
              )}
            </div>
          </div>
        )}
      </div>
    </DrawerShell>
  )
}
