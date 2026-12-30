import { Sparkles } from 'lucide-react'
import { RangeSlider } from '../../components/MotionPrimitives'
import { LyricsTypographySection } from './LyricsTypographySection'
import { SpectrumThumbnail } from './PlayerSkinPreviews'
import {
  getLyricsMotionLabel,
  getSpectrumStyleLabel,
  LYRICS_MOTION_OPTIONS,
  type PerSkinAppearance,
  type PlayerSkinId,
  type PlayerSkinPreset,
  SPECTRUM_STYLE_OPTIONS,
  usePlayerSkinStore,
} from './playerSkinStore'
import { SpectrumTuningSliders } from './SpectrumTuningSliders'

export interface SingleSkinDetailViewProps {
  skinId: PlayerSkinId
  skin: PlayerSkinPreset
  config: PerSkinAppearance
}

/** 二级页：单皮肤专属定制（固有外观 + 按需覆写全局歌词/频谱）。 */
export function SingleSkinDetailView({
  skinId,
  skin,
  config,
}: SingleSkinDetailViewProps) {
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
  const updateSkinAppearance = usePlayerSkinStore((s) => s.updateSkinAppearance)

  return (
    <div className="space-y-5">
      {skin.configurable ? (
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
                  checked={config.followAppTheme}
                  onChange={(e) =>
                    updateSkinAppearance(skinId, {
                      followAppTheme: e.target.checked,
                    })
                  }
                  className="h-4 w-4 accent-[var(--accent-primary)]"
                />
              </label>
            </div>

            {!config.followAppTheme && (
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
                  const selected = config.bgTone === tone
                  return (
                    <button
                      key={tone}
                      type="button"
                      onClick={() =>
                        updateSkinAppearance(skinId, {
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
                const selected = config.lyricsAlign === align
                return (
                  <button
                    key={align}
                    type="button"
                    onClick={() =>
                      updateSkinAppearance(skinId, {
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
                          align === 'center' ? 'items-center' : 'items-start'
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
            「{skin.name}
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
          {config.lyricsMotion != null ? (
            <button
              type="button"
              onClick={() =>
                updateSkinAppearance(skinId, {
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
            const isOverridden = config.lyricsMotion === opt.id
            const isInheritedActive =
              config.lyricsMotion == null && globalLyricsMotion === opt.id
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() =>
                  updateSkinAppearance(skinId, {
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
              {(config.lyricsBlur ?? globalLyricsBlur).toFixed(1)} px
              {config.lyricsBlur == null ? ' · 全局' : ''}
            </span>
            {config.lyricsBlur != null && (
              <button
                type="button"
                onClick={() =>
                  updateSkinAppearance(skinId, {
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
              config.lyricsBlur != null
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
            value={config.lyricsBlur ?? globalLyricsBlur}
            min={0}
            max={4}
            step={0.2}
            onChange={(val) =>
              updateSkinAppearance(skinId, { lyricsBlur: val })
            }
            formatTooltip={(v) => `${v.toFixed(1)} px`}
            ariaLabel={`${skin.name} 歌词模糊程度`}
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
        scopeLabel={`${skin.name} `}
        font={config.lyricsFontOverride ?? globalLyricsFont}
        fontWeight={config.lyricsFontWeight ?? globalLyricsFontWeight}
        fontSize={config.lyricsFontSize ?? globalLyricsFontSize}
        fontOverridden={config.lyricsFontOverride != null}
        weightOverridden={config.lyricsFontWeight != null}
        sizeOverridden={config.lyricsFontSize != null}
        showInheritanceTag
        globalFontFallback={globalLyricsFont}
        allowManageLibrary={false}
        onChangeFont={(nextFont) =>
          updateSkinAppearance(skinId, {
            lyricsFontOverride: nextFont,
          })
        }
        onChangeWeight={(nextWeight) =>
          updateSkinAppearance(skinId, {
            lyricsFontWeight: nextWeight,
          })
        }
        onChangeSize={(nextSize) =>
          updateSkinAppearance(skinId, {
            lyricsFontSize: nextSize,
          })
        }
        onResetFont={() =>
          updateSkinAppearance(skinId, {
            lyricsFontOverride: null,
          })
        }
        onResetWeight={() =>
          updateSkinAppearance(skinId, {
            lyricsFontWeight: null,
          })
        }
        onResetSize={() =>
          updateSkinAppearance(skinId, {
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
          {config.spectrumStyle != null ? (
            <button
              type="button"
              onClick={() =>
                updateSkinAppearance(skinId, {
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
            const isOverridden = config.spectrumStyle === opt.id
            const isInheritedActive =
              config.spectrumStyle == null && globalSpectrumStyle === opt.id
            return (
              <button
                key={opt.id}
                type="button"
                onClick={() =>
                  updateSkinAppearance(skinId, {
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
        {(config.spectrumStyle ?? globalSpectrumStyle) !== 'none' && (
          <SpectrumTuningSliders
            scopeLabel={`${skin.name} `}
            height={config.spectrumHeight ?? globalSpectrumHeight}
            intensity={config.spectrumIntensity ?? globalSpectrumIntensity}
            opacity={config.spectrumOpacity ?? globalSpectrumOpacity}
            heightOverridden={config.spectrumHeight != null}
            intensityOverridden={config.spectrumIntensity != null}
            opacityOverridden={config.spectrumOpacity != null}
            showInheritanceTag
            onChangeHeight={(val) =>
              updateSkinAppearance(skinId, {
                spectrumHeight: val,
              })
            }
            onChangeIntensity={(val) =>
              updateSkinAppearance(skinId, {
                spectrumIntensity: val,
              })
            }
            onChangeOpacity={(val) =>
              updateSkinAppearance(skinId, {
                spectrumOpacity: val,
              })
            }
            onResetHeight={() =>
              updateSkinAppearance(skinId, {
                spectrumHeight: null,
              })
            }
            onResetIntensity={() =>
              updateSkinAppearance(skinId, {
                spectrumIntensity: null,
              })
            }
            onResetOpacity={() =>
              updateSkinAppearance(skinId, {
                spectrumOpacity: null,
              })
            }
          />
        )}
      </div>
    </div>
  )
}
