import { RotateCcw } from 'lucide-react'
import { useEffect, useState } from 'react'
import { RangeSlider } from '../../components/MotionPrimitives'
import {
  DEFAULT_SPECTRUM_HEIGHT,
  DEFAULT_SPECTRUM_INTENSITY,
  DEFAULT_SPECTRUM_OPACITY,
  resolveAdaptiveSpectrumHeight,
  SPECTRUM_HEIGHT_MAX,
  SPECTRUM_HEIGHT_MIN,
  SPECTRUM_INTENSITY_MAX,
  SPECTRUM_INTENSITY_MIN,
  SPECTRUM_OPACITY_MAX,
  SPECTRUM_OPACITY_MIN,
  type SpectrumHeightSetting,
} from './playerSkinStore'

export interface SpectrumTuningSlidersProps {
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
export function SpectrumTuningSliders({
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
