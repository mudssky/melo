import { Palette, RotateCcw, Sparkles, Type, X } from 'lucide-react'
import {
  MotionTabIndicator,
  PopoverShell,
} from '../../components/MotionPrimitives'
import {
  ACCENT_SWATCHES,
  MOTION_MODE_OPTIONS,
  SKIN_PRESETS,
  UI_FONT_PRESETS,
  UI_FONT_SCALE_OPTIONS,
  useSkinStore,
} from './skinStore'

interface SkinCenterPopoverProps {
  open: boolean
  onClose: () => void
}

/**
 * 顶栏一键唤出的「外观与换肤中心」面板：提供 5 套内置皮肤（3 浅 + 2 深）、自定义强调色、界面字号缩放与中文字体风格切换。
 *
 * # 参数
 * - `open`：是否展示面板
 * - `onClose`：关闭回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function SkinCenterPopover({ open, onClose }: SkinCenterPopoverProps) {
  const {
    skinId,
    customAccent,
    fontScale,
    fontPreset,
    motionMode,
    setSkin,
    setCustomAccent,
    setFontScale,
    setFontPreset,
    setMotionMode,
  } = useSkinStore()

  const activePreset =
    SKIN_PRESETS.find((preset) => preset.id === skinId) ?? SKIN_PRESETS[0]
  const currentAccent = customAccent ?? activePreset.defaultAccent

  return (
    <PopoverShell
      open={open}
      onClose={onClose}
      ariaLabel="外观与换肤中心"
      className="fixed top-14 right-4 w-80"
    >
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-1.5 font-semibold">
          <Palette
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>外观与换肤中心</span>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
          aria-label="关闭换肤中心"
        >
          <X
            className="h-3.5 w-3.5"
            style={{ color: 'var(--text-secondary)' }}
          />
        </button>
      </div>

      <div className="mb-2 text-xs" style={{ color: 'var(--text-muted)' }}>
        精选皮肤预设（3 浅 + 2 深）
      </div>
      <div className="mb-3.5 grid grid-cols-2 gap-2">
        {SKIN_PRESETS.map((preset) => {
          const active = preset.id === skinId
          return (
            <button
              key={preset.id}
              type="button"
              onClick={() => setSkin(preset.id)}
              className="flex items-center gap-2 rounded-lg border px-2.5 py-2 text-left text-xs transition"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: active
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: 'var(--text-primary)',
                boxShadow: active ? '0 0 0 1px var(--accent-primary)' : 'none',
              }}
            >
              <span
                className="h-5 w-5 shrink-0 rounded-full border"
                style={{
                  background: preset.swatch,
                  borderColor: 'rgba(128,128,128,0.28)',
                }}
              />
              <span className="truncate">{preset.name}</span>
            </button>
          )
        })}
      </div>

      <div className="mb-2 flex items-center justify-between text-xs">
        <span style={{ color: 'var(--text-muted)' }}>自定义强调色</span>
        {customAccent && (
          <button
            type="button"
            onClick={() => setCustomAccent(null)}
            className="inline-flex items-center gap-1 text-xs hover:underline"
            style={{ color: 'var(--text-secondary)' }}
          >
            <RotateCcw className="h-3 w-3" />
            恢复预设
          </button>
        )}
      </div>

      <div className="mb-3.5 flex items-center gap-2">
        {ACCENT_SWATCHES.map((hex) => {
          const selected = currentAccent.toLowerCase() === hex.toLowerCase()
          return (
            <button
              key={hex}
              type="button"
              onClick={() => setCustomAccent(hex)}
              className="h-5 w-5 rounded-full border-2 transition"
              style={{
                background: hex,
                borderColor: selected ? 'var(--text-primary)' : 'transparent',
                transform: selected ? 'scale(1.12)' : 'none',
              }}
              aria-label={`选择强调色 ${hex}`}
            />
          )
        })}
        <label className="ml-auto flex cursor-pointer items-center gap-1 text-xs">
          <span style={{ color: 'var(--text-secondary)' }}>自由拾色</span>
          <input
            type="color"
            value={currentAccent}
            onChange={(e) => setCustomAccent(e.target.value)}
            className="h-6 w-6 cursor-pointer border-0 bg-transparent p-0"
          />
        </label>
      </div>

      {/* Font Scale & Typography */}
      <div
        className="border-t pt-3"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="mb-2 flex items-center justify-between text-xs">
          <span
            className="inline-flex items-center gap-1"
            style={{ color: 'var(--text-muted)' }}
          >
            <Type className="h-3.5 w-3.5" />
            界面整体字号缩放
          </span>
          <span
            className="font-mono-num"
            style={{ color: 'var(--text-secondary)' }}
          >
            {fontScale}%
          </span>
        </div>
        <div className="mb-3 grid grid-cols-5 gap-1">
          {UI_FONT_SCALE_OPTIONS.map((scale) => {
            const active = fontScale === scale
            return (
              <button
                key={scale}
                type="button"
                onClick={() => setFontScale(scale)}
                className="font-mono-num rounded-md border py-1 text-xs transition"
                style={{
                  background: active
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                  borderColor: active
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                  fontWeight: active ? 600 : 400,
                }}
              >
                {scale}%
              </button>
            )
          })}
        </div>

        <div className="mb-1.5 text-xs" style={{ color: 'var(--text-muted)' }}>
          中文字体风格
        </div>
        <div className="grid grid-cols-3 gap-1.5">
          {UI_FONT_PRESETS.map((preset) => {
            const active = fontPreset === preset.id
            return (
              <button
                key={preset.id}
                type="button"
                onClick={() => setFontPreset(preset.id)}
                className="rounded-md border px-2 py-1.5 text-xs transition"
                style={{
                  background: active
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                  borderColor: active
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-primary)',
                  fontWeight: active ? 600 : 400,
                }}
              >
                {preset.name}
              </button>
            )
          })}
        </div>

        <div className="mt-3 mb-1.5 flex items-center justify-between text-xs">
          <span
            className="inline-flex items-center gap-1"
            style={{ color: 'var(--text-muted)' }}
          >
            <Sparkles className="h-3.5 w-3.5" />
            界面交互动效
          </span>
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            {
              MOTION_MODE_OPTIONS.find((item) => item.id === motionMode)
                ?.description
            }
          </span>
        </div>
        <div
          className="grid grid-cols-3 gap-1 rounded-lg border p-0.5"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {MOTION_MODE_OPTIONS.map((option) => {
            const active = motionMode === option.id
            return (
              <button
                key={option.id}
                type="button"
                aria-pressed={active}
                onClick={() => setMotionMode(option.id)}
                className="relative rounded-md px-2 py-1 text-xs transition-colors"
                style={{
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                  fontWeight: active ? 600 : 400,
                }}
              >
                {active && (
                  <MotionTabIndicator
                    layoutId="skin-center-motion-mode"
                    className="rounded-md border"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--accent-primary)',
                    }}
                  />
                )}
                <span className="relative z-10">{option.name}</span>
              </button>
            )
          })}
        </div>
      </div>
    </PopoverShell>
  )
}
