import { Sparkles } from 'lucide-react'
import { RangeSlider } from '../../components/MotionPrimitives'
import { LyricsTypographySection } from './LyricsTypographySection'
import { SpectrumThumbnail } from './PlayerSkinPreviews'
import {
  LYRICS_MOTION_OPTIONS,
  SPECTRUM_STYLE_OPTIONS,
  usePlayerSkinStore,
} from './playerSkinStore'
import { SpectrumTuningSliders } from './SpectrumTuningSliders'

/** 一级 Tab 2：全局默认表现（跨全部未覆写皮肤共享）。 */
export function GlobalAppearanceTab() {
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

  return (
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
  )
}
