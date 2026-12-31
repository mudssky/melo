import { Columns2, Image as ImageIcon, Play, X } from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { ModalShell } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { findActiveLyricIndex, parseRichLyrics } from '../../lib/lyrics'

export type CoverLightboxFocus = 'compare' | 'current' | 'candidate'

interface CoverLightboxModalProps {
  open: boolean
  initialFocus?: CoverLightboxFocus
  currentCoverUrl: string | null
  currentDimensions?: { width: number; height: number } | null
  candidateCoverUrl: string | null
  candidateDimensions?: { width: number; height: number } | null
  candidateSourceLabel?: string | null
  onClose: () => void
}

/**
 * 刮削封面高清大图灯箱：
 * - 支持「并排对比 / 仅看当前 / 仅看候选」三态切换，显示两侧真实像素尺寸；
 * - 复用 `ModalShell` 顶层 `Esc` 栈，按 `Esc` 仅关闭灯箱，不关闭下方刮削弹窗。
 */
export function CoverLightboxModal({
  open,
  initialFocus = 'compare',
  currentCoverUrl,
  currentDimensions,
  candidateCoverUrl,
  candidateDimensions,
  candidateSourceLabel,
  onClose,
}: CoverLightboxModalProps) {
  const [focus, setFocus] = useState<CoverLightboxFocus>(initialFocus)

  useEffect(() => {
    if (open) {
      setFocus(initialFocus)
    }
  }, [open, initialFocus])

  const effectiveFocus: CoverLightboxFocus =
    focus === 'current' && !currentCoverUrl
      ? 'candidate'
      : focus === 'candidate' && !candidateCoverUrl
        ? 'current'
        : focus

  const formatDim = (dim?: { width: number; height: number } | null) =>
    dim && dim.width > 0 && dim.height > 0 ? `${dim.width}×${dim.height}` : null

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      ariaLabel="高清封面大图对比"
      zIndexClassName="z-[72]"
      panelClassName="flex max-h-[88vh] w-full max-w-4xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
      panelStyle={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-strong)',
        color: 'var(--text-primary)',
      }}
    >
      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-3"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-2 text-sm font-semibold">
          <ImageIcon
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>高清封面预览</span>
        </div>

        <div className="flex items-center gap-1.5">
          {(
            [
              ['compare', '并排对比'],
              ['current', '仅看当前'],
              ['candidate', '仅看候选'],
            ] as const
          ).map(([mode, label]) => {
            const disabled =
              (mode === 'current' && !currentCoverUrl) ||
              (mode === 'candidate' && !candidateCoverUrl)
            const active = effectiveFocus === mode
            return (
              <button
                key={mode}
                type="button"
                disabled={disabled}
                onClick={() => setFocus(mode)}
                className="h-7 rounded-md border px-2.5 text-xs transition disabled:opacity-40"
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
                {label}
              </button>
            )
          })}
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭高清封面预览"
            className="ml-1 inline-flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
            style={{ color: 'var(--text-secondary)' }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      <div
        className={`grid flex-1 gap-4 overflow-y-auto p-5 ${
          effectiveFocus === 'compare'
            ? 'grid-cols-1 md:grid-cols-2'
            : 'grid-cols-1'
        }`}
      >
        {(effectiveFocus === 'compare' || effectiveFocus === 'current') && (
          <div className="flex flex-col items-center gap-2.5">
            <div className="flex items-center gap-2 text-xs">
              <span className="font-medium">当前封面</span>
              {formatDim(currentDimensions) && (
                <span
                  className="font-mono-num rounded px-1.5 py-0.5 text-[11px]"
                  style={{
                    background: 'var(--bg-surface)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  {formatDim(currentDimensions)}
                </span>
              )}
            </div>
            <div
              className="flex aspect-square w-full max-w-[440px] items-center justify-center overflow-hidden rounded-xl border"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              {currentCoverUrl ? (
                <img
                  src={currentCoverUrl}
                  alt="当前高清封面"
                  className="h-full w-full object-contain"
                />
              ) : (
                <div
                  className="flex flex-col items-center gap-1.5 text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <ImageIcon className="h-7 w-7 opacity-40" />
                  <span>当前无封面</span>
                </div>
              )}
            </div>
          </div>
        )}

        {(effectiveFocus === 'compare' || effectiveFocus === 'candidate') && (
          <div className="flex flex-col items-center gap-2.5">
            <div className="flex items-center gap-2 text-xs">
              <span className="font-medium">
                候选封面
                {candidateSourceLabel ? ` · ${candidateSourceLabel}` : ''}
              </span>
              {formatDim(candidateDimensions) && (
                <span
                  className="font-mono-num rounded px-1.5 py-0.5 text-[11px]"
                  style={{
                    background: 'var(--accent-soft)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  {formatDim(candidateDimensions)}
                </span>
              )}
            </div>
            <div
              className="flex aspect-square w-full max-w-[440px] items-center justify-center overflow-hidden rounded-xl border"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              {candidateCoverUrl ? (
                <img
                  src={candidateCoverUrl}
                  alt="候选高清封面"
                  className="h-full w-full object-contain"
                />
              ) : (
                <div
                  className="flex flex-col items-center gap-1.5 text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <ImageIcon className="h-7 w-7 opacity-40" />
                  <span>暂无候选封面</span>
                </div>
              )}
            </div>
          </div>
        )}
      </div>
    </ModalShell>
  )
}

type LyricsPreviewMode = 'readable' | 'raw' | 'compare'

interface ReadableLyricsPreviewProps {
  lyricsText: string | null
  currentLyrics?: string | null
  loading?: boolean
  durationSeconds?: number | null
  /** 若刮削曲目正是当前正在播放的歌曲，支持同步高亮与点击行跳转对轴。 */
  isCurrentPlayingTrack?: boolean
  positionSeconds?: number
  onSeekTo?: (seconds: number) => void
  emptyText?: string
}

function renderFormattedLyricsList(opts: {
  raw: string
  durationSeconds?: number | null
  activeIdx?: number
  onSeekTo?: (seconds: number) => void
}) {
  const richLines = parseRichLyrics(opts.raw, null, opts.durationSeconds)
  if (richLines.length > 0) {
    const seenCounts = new Map<string, number>()
    const keyedLines = richLines.map((line) => {
      const base = `${line.timestampSeconds}-${line.text}`
      const occ = (seenCounts.get(base) ?? 0) + 1
      seenCounts.set(base, occ)
      return { line, key: `${base}#${occ}` }
    })

    return (
      <div className="space-y-1">
        {keyedLines.map(({ line, key }, idx) => {
          const isActive = opts.activeIdx === idx
          const content = (
            <div className="flex w-full items-start gap-2 text-left">
              <span
                className="font-mono-num mt-0.5 w-11 shrink-0 text-[10.5px]"
                style={{
                  color: isActive
                    ? 'var(--accent-primary)'
                    : 'var(--text-muted)',
                }}
              >
                {formatDuration(line.timestampSeconds)}
              </span>
              <div className="min-w-0 flex-1">
                <div
                  className="break-words text-xs leading-relaxed"
                  style={{
                    color: isActive
                      ? 'var(--accent-primary)'
                      : 'var(--text-primary)',
                    fontWeight: isActive ? 600 : 400,
                  }}
                >
                  {line.text}
                </div>
                {line.translatedText && (
                  <div
                    className="break-words text-[11px] leading-snug"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {line.translatedText}
                  </div>
                )}
              </div>
              {opts.onSeekTo && (
                <Play
                  className="mt-1 h-3 w-3 shrink-0 opacity-0 transition group-hover:opacity-75"
                  style={{ color: 'var(--accent-primary)' }}
                />
              )}
            </div>
          )

          if (opts.onSeekTo) {
            return (
              <button
                key={key}
                type="button"
                onClick={() => opts.onSeekTo?.(line.timestampSeconds)}
                title="点击跳转到此处试听对轴"
                className="group flex w-full rounded px-2 py-1 transition hover:bg-[var(--bg-hover)]"
                style={{
                  background: isActive ? 'var(--accent-soft)' : undefined,
                }}
              >
                {content}
              </button>
            )
          }

          return (
            <div
              key={key}
              className="rounded px-2 py-1"
              style={{
                background: isActive ? 'var(--accent-soft)' : undefined,
              }}
            >
              {content}
            </div>
          )
        })}
      </div>
    )
  }

  return (
    <div
      className="whitespace-pre-wrap px-2 py-1 text-xs leading-relaxed"
      style={{ color: 'var(--text-primary)' }}
    >
      {opts.raw}
    </div>
  )
}

/**
 * 可读歌词预览面板：
 * - 默认解析 YRC/QRC/KRC/LRC/TTML 为干净的时间戳 + 正文 + 双语译文，取消 2400 字截断；
 * - 支持「可读预览 | 原始文本 | 对比现有」切换；
 * - 当目标曲目正是当前播放歌曲时，实时高亮当前行并支持点击歌词直接跳转试听对轴。
 */
export function ReadableLyricsPreview({
  lyricsText,
  currentLyrics,
  loading = false,
  durationSeconds,
  isCurrentPlayingTrack = false,
  positionSeconds = 0,
  onSeekTo,
  emptyText = '未在该来源找到歌词，可尝试点击上方「换歌词源」',
}: ReadableLyricsPreviewProps) {
  const [mode, setMode] = useState<LyricsPreviewMode>('readable')
  const hasCurrentLyrics = Boolean(currentLyrics?.trim())

  const parsedCandidate = useMemo(
    () =>
      lyricsText ? parseRichLyrics(lyricsText, null, durationSeconds) : [],
    [lyricsText, durationSeconds],
  )

  const activeIdx = useMemo(() => {
    if (!isCurrentPlayingTrack || parsedCandidate.length === 0) return -1
    return findActiveLyricIndex(parsedCandidate, positionSeconds)
  }, [isCurrentPlayingTrack, parsedCandidate, positionSeconds])

  const effectiveMode: LyricsPreviewMode =
    mode === 'compare' && !hasCurrentLyrics ? 'readable' : mode

  return (
    <div className="space-y-1.5">
      <div className="flex flex-wrap items-center justify-between gap-2 text-[11px]">
        <div className="inline-flex items-center gap-1">
          {(
            [
              ['readable', '可读预览'],
              ['raw', '原始文本'],
              ...(hasCurrentLyrics ? ([['compare', '对比现有']] as const) : []),
            ] as const
          ).map(([tab, label]) => {
            const active = effectiveMode === tab
            return (
              <button
                key={tab}
                type="button"
                onClick={() => setMode(tab)}
                className="inline-flex h-6 items-center gap-1 rounded border px-2 transition"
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
                {tab === 'compare' && <Columns2 className="h-3 w-3" />}
                <span>{label}</span>
              </button>
            )
          })}
        </div>

        <span style={{ color: 'var(--text-muted)' }}>
          {parsedCandidate.length > 0
            ? `共 ${parsedCandidate.length} 行${isCurrentPlayingTrack && onSeekTo ? ' · 点击歌词可跳转对轴' : ''}`
            : lyricsText
              ? '纯文本歌词'
              : ''}
        </span>
      </div>

      {loading ? (
        <div
          className="flex h-32 items-center justify-center rounded border text-xs"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          正在拉取精准歌词…
        </div>
      ) : !lyricsText ? (
        <div
          className="flex h-24 items-center justify-center rounded border px-3 text-center text-xs"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          {emptyText}
        </div>
      ) : effectiveMode === 'raw' ? (
        <pre
          className="max-h-56 overflow-y-auto whitespace-pre-wrap rounded border p-2.5 font-mono text-[11px]"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          {lyricsText}
        </pre>
      ) : effectiveMode === 'compare' && hasCurrentLyrics ? (
        <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
          <div
            className="max-h-56 overflow-y-auto rounded border p-2"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div
              className="mb-1.5 border-b pb-1 text-[10.5px] font-medium"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              当前歌词
            </div>
            {renderFormattedLyricsList({
              raw: currentLyrics ?? '',
              durationSeconds,
            })}
          </div>
          <div
            className="max-h-56 overflow-y-auto rounded border p-2"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--accent-primary)',
            }}
          >
            <div
              className="mb-1.5 border-b pb-1 text-[10.5px] font-medium"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--accent-primary)',
              }}
            >
              候选歌词
            </div>
            {renderFormattedLyricsList({
              raw: lyricsText,
              durationSeconds,
              activeIdx,
              onSeekTo: isCurrentPlayingTrack ? onSeekTo : undefined,
            })}
          </div>
        </div>
      ) : (
        <div
          className="max-h-56 overflow-y-auto rounded border p-2"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {renderFormattedLyricsList({
            raw: lyricsText,
            durationSeconds,
            activeIdx,
            onSeekTo: isCurrentPlayingTrack ? onSeekTo : undefined,
          })}
        </div>
      )}
    </div>
  )
}
