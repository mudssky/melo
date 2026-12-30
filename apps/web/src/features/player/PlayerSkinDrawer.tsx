import {
  ArrowLeft,
  AudioLines,
  Check,
  ChevronRight,
  Pencil,
  RotateCcw,
  Sparkles,
  X,
} from 'lucide-react'
import { useState } from 'react'
import { DrawerShell, RangeSlider } from '../../components/MotionPrimitives'
import {
  getLyricsMotionLabel,
  getPlayerSkinPreset,
  getSpectrumStyleLabel,
  LYRICS_MOTION_OPTIONS,
  PLAYER_SKINS,
  type PlayerSkinId,
  SPECTRUM_STYLE_OPTIONS,
  type SpectrumStyle,
  usePlayerSkinStore,
} from './playerSkinStore'

interface PlayerSkinDrawerProps {
  open: boolean
  onClose: () => void
}

type DrawerPanel =
  | { kind: 'gallery' }
  | { kind: 'edit-skin'; skinId: PlayerSkinId }
  | { kind: 'lyrics' }
  | { kind: 'spectrum' }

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
 * 沉浸播放页换肤与外观抽屉（1A + 2A 分层架构）：
 * - 一级页：纯净皮肤画廊（点卡面即时切皮肤；可定制皮肤右下角提供小铅笔按钮进入二级定制页）+ 底部「通用表现」入口（歌词表现 / 音频频谱，跨全部皮肤共享）；
 * - 二级页：按入口分别承接「单皮肤外观定制（背景+版式，按皮肤独立记忆）」、「通用歌词表现」与「音频频谱样式」。
 */
export function PlayerSkinDrawer({ open, onClose }: PlayerSkinDrawerProps) {
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const skinConfigs = usePlayerSkinStore((s) => s.skinConfigs)
  const lyricsMotion = usePlayerSkinStore((s) => s.lyricsMotion)
  const lyricsBlur = usePlayerSkinStore((s) => s.lyricsBlur)
  const spectrumStyle = usePlayerSkinStore((s) => s.spectrumStyle)

  const setSkinId = usePlayerSkinStore((s) => s.setSkinId)
  const updateSkinAppearance = usePlayerSkinStore((s) => s.updateSkinAppearance)
  const resetSkinConfig = usePlayerSkinStore((s) => s.resetSkinConfig)
  const setLyricsMotion = usePlayerSkinStore((s) => s.setLyricsMotion)
  const setLyricsBlur = usePlayerSkinStore((s) => s.setLyricsBlur)
  const setSpectrumStyle = usePlayerSkinStore((s) => s.setSpectrumStyle)

  const [panel, setPanel] = useState<DrawerPanel>({ kind: 'gallery' })

  const handleClose = () => {
    setPanel({ kind: 'gallery' })
    onClose()
  }

  const editingSkin =
    panel.kind === 'edit-skin' ? getPlayerSkinPreset(panel.skinId) : null
  const editingAppearance =
    panel.kind === 'edit-skin'
      ? (skinConfigs[panel.skinId] ??
        getPlayerSkinPreset(panel.skinId).defaultAppearance)
      : null

  return (
    <DrawerShell
      open={open}
      onClose={handleClose}
      ariaLabel="播放页换肤与外观设置"
      widthClassName="w-[400px] max-w-[94vw]"
    >
      {/* 顶栏：一级画廊 vs 二级子页（带返回箭头） */}
      <div
        className="flex shrink-0 items-center justify-between border-b px-4 py-3.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        {panel.kind === 'gallery' ? (
          <div>
            <h3 className="text-sm font-semibold">播放页外观</h3>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              点击卡片切换皮肤，点右下角铅笔可微调该皮肤外观
            </p>
          </div>
        ) : (
          <div className="flex min-w-0 items-center gap-2">
            <button
              type="button"
              onClick={() => setPanel({ kind: 'gallery' })}
              aria-label="返回皮肤画廊"
              className="melo-pressable inline-flex h-7 w-7 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-secondary)' }}
            >
              <ArrowLeft className="h-4 w-4" />
            </button>
            <div className="min-w-0">
              <h3 className="truncate text-sm font-semibold">
                {panel.kind === 'edit-skin' && editingSkin
                  ? `定制 · ${editingSkin.name}`
                  : panel.kind === 'lyrics'
                    ? '通用歌词表现'
                    : '音频频谱'}
              </h3>
              <p
                className="mt-0.5 truncate text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                {panel.kind === 'edit-skin'
                  ? '仅对当前皮肤生效，切换皮肤各自独立记忆'
                  : '全局共享设置，对全部播放页皮肤生效'}
              </p>
            </div>
          </div>
        )}

        <div className="flex shrink-0 items-center gap-1">
          {panel.kind === 'edit-skin' && (
            <button
              type="button"
              onClick={() => resetSkinConfig(panel.skinId)}
              title="恢复该皮肤默认外观"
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

      {/* 主体内容区 */}
      <div className="flex-1 overflow-y-auto p-4">
        {panel.kind === 'gallery' && (
          <div className="space-y-5">
            {/* 1. 纯净皮肤画廊 */}
            <div>
              <div
                className="mb-2.5 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                选择皮肤
              </div>
              <div className="grid grid-cols-2 gap-3">
                {PLAYER_SKINS.map((skin) => {
                  const selected = skin.id === skinId
                  const savedAppearance =
                    skinConfigs[skin.id] ?? skin.defaultAppearance
                  const isDarkPreview =
                    !skin.configurable || savedAppearance.bgTone === 'dark'
                  const previewBg =
                    skin.configurable && savedAppearance.bgTone === 'dark'
                      ? 'linear-gradient(135deg, #101d35 0%, #261938 55%, #0e131b 100%)'
                      : skin.previewGradient

                  return (
                    <div
                      key={skin.id}
                      className="group relative flex flex-col overflow-hidden rounded-xl border transition"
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
                          <SkinMiniStage
                            skinId={skin.id}
                            darkBg={isDarkPreview}
                          />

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
                                {savedAppearance.bgTone === 'dark'
                                  ? '深色'
                                  : '浅色'}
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

                      {/* 仅可定制皮肤在预览区右下角显示小铅笔编辑按钮 */}
                      {skin.configurable && (
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation()
                            setSkinId(skin.id)
                            setPanel({ kind: 'edit-skin', skinId: skin.id })
                          }}
                          title={`定制「${skin.name}」外观`}
                          aria-label={`定制 ${skin.name}`}
                          className="melo-pressable absolute top-[62px] right-2 flex h-6 w-6 items-center justify-center rounded-full border shadow-sm backdrop-blur-md transition hover:scale-105 hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                          style={{
                            background: isDarkPreview
                              ? 'rgba(15, 23, 42, 0.72)'
                              : 'rgba(255, 255, 255, 0.85)',
                            borderColor: isDarkPreview
                              ? 'rgba(255, 255, 255, 0.2)'
                              : 'rgba(15, 23, 42, 0.12)',
                            color: isDarkPreview ? '#f8fafc' : '#334155',
                          }}
                        >
                          <Pencil className="h-3 w-3" />
                        </button>
                      )}
                    </div>
                  )
                })}
              </div>
            </div>

            {/* 2. 全局通用表现（抽离出皮肤，跨全部 4 套皮肤共享） */}
            <div>
              <div className="mb-2 flex items-center justify-between">
                <span
                  className="text-xs font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  通用表现
                </span>
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  跨全部皮肤共享
                </span>
              </div>

              <div className="space-y-2">
                <button
                  type="button"
                  onClick={() => setPanel({ kind: 'lyrics' })}
                  className="melo-pressable flex w-full items-center justify-between gap-3 rounded-xl border px-3.5 py-3 text-left transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
                      style={{
                        background: 'var(--accent-soft)',
                        color: 'var(--accent-primary)',
                      }}
                    >
                      <Sparkles className="h-4 w-4" />
                    </span>
                    <div className="min-w-0">
                      <div className="text-xs font-semibold">歌词表现</div>
                      <div
                        className="mt-0.5 truncate text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {getLyricsMotionLabel(lyricsMotion)} · 模糊{' '}
                        {lyricsBlur.toFixed(1)} px
                      </div>
                    </div>
                  </div>
                  <ChevronRight
                    className="h-4 w-4 shrink-0"
                    style={{ color: 'var(--text-muted)' }}
                  />
                </button>

                <button
                  type="button"
                  onClick={() => setPanel({ kind: 'spectrum' })}
                  className="melo-pressable flex w-full items-center justify-between gap-3 rounded-xl border px-3.5 py-3 text-left transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <span
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
                      style={{
                        background: 'var(--accent-soft)',
                        color: 'var(--accent-primary)',
                      }}
                    >
                      <AudioLines className="h-4 w-4" />
                    </span>
                    <div className="min-w-0">
                      <div className="text-xs font-semibold">音频频谱</div>
                      <div
                        className="mt-0.5 truncate text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {getSpectrumStyleLabel(spectrumStyle)}
                      </div>
                    </div>
                  </div>
                  <ChevronRight
                    className="h-4 w-4 shrink-0"
                    style={{ color: 'var(--text-muted)' }}
                  />
                </button>
              </div>
            </div>
          </div>
        )}

        {/* 二级页 A：单皮肤专属外观（仅背景色 + 封面与歌词版式） */}
        {panel.kind === 'edit-skin' && editingAppearance && (
          <div className="space-y-5">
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
                    checked={editingAppearance.followAppTheme}
                    onChange={(e) =>
                      updateSkinAppearance(panel.skinId, {
                        followAppTheme: e.target.checked,
                      })
                    }
                    className="h-4 w-4 accent-[var(--accent-primary)]"
                  />
                </label>
              </div>

              {!editingAppearance.followAppTheme && (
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
                    const selected = editingAppearance.bgTone === tone
                    return (
                      <button
                        key={tone}
                        type="button"
                        onClick={() =>
                          updateSkinAppearance(panel.skinId, { bgTone: tone })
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
                  const selected = editingAppearance.lyricsAlign === align
                  return (
                    <button
                      key={align}
                      type="button"
                      onClick={() =>
                        updateSkinAppearance(panel.skinId, {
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
          </div>
        )}

        {/* 二级页 B：全局歌词表现 */}
        {panel.kind === 'lyrics' && (
          <div className="space-y-5">
            <div>
              <div
                className="mb-2 text-xs font-semibold"
                style={{ color: 'var(--text-secondary)' }}
              >
                歌词动效
              </div>
              <div className="grid grid-cols-2 gap-2.5">
                {LYRICS_MOTION_OPTIONS.map((opt) => {
                  const selected = lyricsMotion === opt.id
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
          </div>
        )}

        {/* 二级页 C：全局音频频谱 */}
        {panel.kind === 'spectrum' && (
          <div className="grid grid-cols-2 gap-2.5">
            {SPECTRUM_STYLE_OPTIONS.map((opt) => {
              const selected = spectrumStyle === opt.id
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setSpectrumStyle(opt.id)}
                  className="flex flex-col items-center justify-between gap-1.5 rounded-xl border p-3 transition"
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
        )}
      </div>
    </DrawerShell>
  )
}
