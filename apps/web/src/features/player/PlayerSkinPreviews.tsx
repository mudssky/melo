import type { PlayerSkinId, SpectrumStyle } from './playerSkinStore'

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

export function SpectrumThumbnail({ style }: { style: SpectrumStyle }) {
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
export function SkinMiniStage({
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
