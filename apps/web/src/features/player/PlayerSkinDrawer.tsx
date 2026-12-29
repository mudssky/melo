import { Check, Sparkles, X } from 'lucide-react'
import { DrawerShell, RangeSlider } from '../../components/MotionPrimitives'
import {
  getPlayerSkinPreset,
  PLAYER_SKINS,
  SPECTRUM_STYLE_OPTIONS,
  type SpectrumStyle,
  usePlayerSkinStore,
} from './playerSkinStore'

interface PlayerSkinDrawerProps {
  open: boolean
  onClose: () => void
}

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
        无频谱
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

/**
 * 沉浸播放页专属换肤抽屉：
 * - 顶部提供 4 套播放页皮肤（支持按皮肤声明是否开放细项配置，部分动效皮肤开箱即用免配置）；
 * - 可配置皮肤支持背景跟随主题色、浅色柔光/深色沉浸背景、歌词居左/居中、歌词轻盈渐变/简约动效、非当前行模糊度滑杆及 5 档音频频谱。
 *
 * # 参数
 * - `open`：是否打开抽屉
 * - `onClose`：关闭回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function PlayerSkinDrawer({ open, onClose }: PlayerSkinDrawerProps) {
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const followAppTheme = usePlayerSkinStore((s) => s.followAppTheme)
  const bgTone = usePlayerSkinStore((s) => s.bgTone)
  const lyricsAlign = usePlayerSkinStore((s) => s.lyricsAlign)
  const lyricsMotion = usePlayerSkinStore((s) => s.lyricsMotion)
  const lyricsBlur = usePlayerSkinStore((s) => s.lyricsBlur)
  const spectrumStyle = usePlayerSkinStore((s) => s.spectrumStyle)

  const setSkinId = usePlayerSkinStore((s) => s.setSkinId)
  const setFollowAppTheme = usePlayerSkinStore((s) => s.setFollowAppTheme)
  const setBgTone = usePlayerSkinStore((s) => s.setBgTone)
  const setLyricsAlign = usePlayerSkinStore((s) => s.setLyricsAlign)
  const setLyricsMotion = usePlayerSkinStore((s) => s.setLyricsMotion)
  const setLyricsBlur = usePlayerSkinStore((s) => s.setLyricsBlur)
  const setSpectrumStyle = usePlayerSkinStore((s) => s.setSpectrumStyle)

  const activeSkin = getPlayerSkinPreset(skinId)

  return (
    <DrawerShell
      open={open}
      onClose={onClose}
      ariaLabel="播放页换肤与频谱设置"
      widthClassName="w-[400px] max-w-[94vw]"
    >
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-3.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div>
          <h3 className="text-sm font-semibold">播放页换肤</h3>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            默认根据当前歌曲封面自动取色，不同皮肤支持各自外观与动效
          </p>
        </div>
        <button
          type="button"
          onClick={onClose}
          aria-label="关闭播放页换肤面板"
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <div className="flex-1 space-y-5 overflow-y-auto p-4">
        {/* 1. 播放页皮肤选择 */}
        <div>
          <div
            className="mb-2 text-xs font-semibold"
            style={{ color: 'var(--text-secondary)' }}
          >
            选择皮肤
          </div>
          <div className="grid grid-cols-2 gap-2.5">
            {PLAYER_SKINS.map((skin) => {
              const selected = skin.id === skinId
              return (
                <button
                  key={skin.id}
                  type="button"
                  onClick={() => setSkinId(skin.id)}
                  className="melo-pressable relative flex flex-col overflow-hidden rounded-xl border text-left transition"
                  style={{
                    borderColor: selected
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    background: 'var(--bg-surface)',
                  }}
                >
                  <div
                    className="relative flex h-16 w-full items-center justify-between px-3"
                    style={{ background: skin.previewGradient }}
                  >
                    <span
                      className="rounded-full px-2 py-0.5 text-[10px] font-medium"
                      style={{
                        background: skin.configurable
                          ? 'rgba(255,255,255,0.75)'
                          : 'rgba(0,0,0,0.45)',
                        color: skin.configurable ? '#222' : '#fff',
                      }}
                    >
                      {skin.configurable ? '可定制' : '动效皮肤'}
                    </span>
                    {selected && (
                      <span
                        className="flex h-5 w-5 items-center justify-center rounded-full text-white"
                        style={{ background: 'var(--accent-primary)' }}
                      >
                        <Check className="h-3 w-3" />
                      </span>
                    )}
                  </div>
                  <div className="p-2.5">
                    <div className="text-xs font-semibold">{skin.name}</div>
                    <div
                      className="mt-0.5 line-clamp-2 text-[10.5px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {skin.tagline}
                    </div>
                  </div>
                </button>
              )
            })}
          </div>
        </div>

        {/* 2. 当前皮肤的专属配置区（仅 configurable 皮肤展示） */}
        {!activeSkin.configurable ? (
          <div
            className="flex items-start gap-2.5 rounded-xl border p-3.5 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <Sparkles
              className="mt-0.5 h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <div>
              <div className="font-medium text-[var(--text-primary)]">
                「{activeSkin.name}」自带专属动效，开箱即用
              </div>
              <p className="mt-1 text-[11px] leading-relaxed opacity-80">
                该皮肤采用完整统一的预设动效与版式，无需额外配置。如需调节浅/深封面取色、歌词模糊度或频谱样式，可切换到「经典黑胶」或「流光方封」。
              </p>
            </div>
          </div>
        ) : (
          <>
            {/* 背景跟随主题色 + 背景色调 */}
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
                    checked={followAppTheme}
                    onChange={(e) => setFollowAppTheme(e.target.checked)}
                    className="h-4 w-4 accent-[var(--accent-primary)]"
                  />
                </label>
              </div>

              {!followAppTheme && (
                <div className="flex items-center gap-3">
                  <button
                    type="button"
                    onClick={() => setBgTone('light')}
                    className="flex flex-col items-center gap-1"
                  >
                    <span
                      className="block h-11 w-11 rounded-xl border-2 transition"
                      style={{
                        background:
                          'linear-gradient(135deg, #f5e6ff 0%, #e5f3ff 52%, #e6faf5 100%)',
                        borderColor:
                          bgTone === 'light'
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                      }}
                    />
                    <span
                      className="text-[11px]"
                      style={{
                        color:
                          bgTone === 'light'
                            ? 'var(--accent-primary)'
                            : 'var(--text-muted)',
                        fontWeight: bgTone === 'light' ? 600 : 400,
                      }}
                    >
                      浅色柔光
                    </span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setBgTone('dark')}
                    className="flex flex-col items-center gap-1"
                  >
                    <span
                      className="block h-11 w-11 rounded-xl border-2 transition"
                      style={{
                        background:
                          'linear-gradient(135deg, #101d35 0%, #2a1834 55%, #0e131b 100%)',
                        borderColor:
                          bgTone === 'dark'
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                      }}
                    />
                    <span
                      className="text-[11px]"
                      style={{
                        color:
                          bgTone === 'dark'
                            ? 'var(--accent-primary)'
                            : 'var(--text-muted)',
                        fontWeight: bgTone === 'dark' ? 600 : 400,
                      }}
                    >
                      深色沉浸
                    </span>
                  </button>
                </div>
              )}
            </div>

            {/* 封面和歌词版式 */}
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
                  const selected = lyricsAlign === align
                  return (
                    <button
                      key={align}
                      type="button"
                      onClick={() => setLyricsAlign(align)}
                      className="relative flex flex-col gap-1.5 rounded-xl border p-2.5 text-left transition"
                      style={{
                        borderColor: selected
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                        background: 'var(--bg-elevated)',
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

            {/* 歌词动效 */}
            <div>
              <div
                className="mb-2 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                歌词动效
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {(
                  [
                    ['glow', '轻盈渐变', '逐字柔滑羽化扫色与轻浮光'],
                    ['bounce', '逐字微弹', '唱到即轻弹上浮，律动感十足'],
                    ['fade', '柔光渐显', '整行柔和跨色渐变与柔光呼吸'],
                    ['simple', '简约', '利落纯色切换，无额外特效'],
                  ] as const
                ).map(([motion, label, hint]) => {
                  const selected = lyricsMotion === motion
                  return (
                    <button
                      key={motion}
                      type="button"
                      onClick={() => setLyricsMotion(motion)}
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
                        {label}
                      </div>
                      <div
                        className="mt-0.5 text-[10.5px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {hint}
                      </div>
                    </button>
                  )
                })}
              </div>
            </div>

            {/* 非当前行歌词模糊程度 */}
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
                  {lyricsBlur.toFixed(1)} px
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
                  value={lyricsBlur}
                  min={0}
                  max={4}
                  step={0.2}
                  onChange={setLyricsBlur}
                  formatTooltip={(v) => `${v.toFixed(1)} px`}
                  ariaLabel="歌词模糊程度"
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

            {/* 频谱样式 */}
            <div>
              <div
                className="mb-2 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                频谱样式
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {SPECTRUM_STYLE_OPTIONS.map((opt) => {
                  const selected = spectrumStyle === opt.id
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
            </div>
          </>
        )}
      </div>
    </DrawerShell>
  )
}
