import { ImagePlus } from 'lucide-react'
import { useRef } from 'react'
import { buildSongArtworkUrl } from '../../api/client'
import {
  ASSET_TARGET_OPTIONS,
  type AssetSaveTarget,
  type EffectiveAssetDestination,
  formatArtworkSourceLabel,
  formatLyricsSourceLabel,
  LYRICS_FORMAT_OPTIONS,
  type SaveCoverScope,
} from './tagEditorPolicy'

interface TagArtworkAndLyricsSectionProps {
  songId: number | null
  title: string
  coverSourceKind: string | null
  lyricsSourceKind: string | null
  lyricsMetaFormat?: string | null
  coverDest: EffectiveAssetDestination
  lyricsDest: EffectiveAssetDestination
  coverDataUrl: string | null
  coverFileName: string | null
  coverLoadFailed: boolean
  onCoverLoadFailed: () => void
  onCoverPick: (file: File | undefined) => void
  onClearCover: () => void
  coverTarget: AssetSaveTarget
  onSelectCoverTarget: (target: AssetSaveTarget) => void
  coverScope: SaveCoverScope
  onCoverScopeChange: (scope: SaveCoverScope) => void
  lyricsTarget: AssetSaveTarget
  onSelectLyricsTarget: (target: AssetSaveTarget) => void
  lyricsFormat: string
  onLyricsFormatChange: (fmt: string) => void
  lyrics: string
  onLyricsChange: (value: string) => void
}

/**
 * 歌曲信息抽屉分区二：封面上传/保存策略与歌词编辑/保存策略区。
 */
export function TagArtworkAndLyricsSection({
  songId,
  title,
  coverSourceKind,
  lyricsSourceKind,
  lyricsMetaFormat,
  coverDest,
  lyricsDest,
  coverDataUrl,
  coverFileName,
  coverLoadFailed,
  onCoverLoadFailed,
  onCoverPick,
  onClearCover,
  coverTarget,
  onSelectCoverTarget,
  coverScope,
  onCoverScopeChange,
  lyricsTarget,
  onSelectLyricsTarget,
  lyricsFormat,
  onLyricsFormatChange,
  lyrics,
  onLyricsChange,
}: TagArtworkAndLyricsSectionProps) {
  const fileInputRef = useRef<HTMLInputElement | null>(null)

  return (
    /* 分区二：封面与歌词（独立保存策略） */
    <section
      className="flex flex-1 flex-col gap-3 rounded-lg border p-3"
      style={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-xs font-semibold">
          <ImagePlus
            className="h-3.5 w-3.5"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>封面与歌词</span>
        </div>
        <div className="flex flex-wrap items-center gap-1 text-[10.5px]">
          <span
            className="rounded px-1.5 py-0.5 font-medium"
            style={{
              background: 'var(--bg-surface)',
              color: 'var(--text-secondary)',
            }}
          >
            封面：{formatArtworkSourceLabel(coverSourceKind)}
          </span>
          <span
            className="rounded px-1.5 py-0.5 font-medium"
            style={{
              background: 'var(--bg-surface)',
              color: 'var(--text-secondary)',
            }}
          >
            歌词：
            {formatLyricsSourceLabel(lyricsSourceKind, lyricsMetaFormat)}
          </span>
        </div>
      </div>

      {/* 封面上传与独立保存策略 */}
      <div
        className="space-y-2 rounded-md border p-2.5"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-3">
          <div
            className="relative flex h-14 w-14 shrink-0 items-center justify-center overflow-hidden rounded-lg border"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {coverDataUrl ? (
              <img
                src={coverDataUrl}
                alt="待保存封面预览"
                className="h-full w-full object-cover"
              />
            ) : songId != null && !coverLoadFailed ? (
              <img
                src={buildSongArtworkUrl(songId, 'thumb')}
                alt={title || '封面'}
                onError={onCoverLoadFailed}
                className="h-full w-full object-cover"
              />
            ) : (
              <ImagePlus
                className="h-5 w-5 opacity-45"
                style={{ color: 'var(--text-muted)' }}
              />
            )}
          </div>

          <div className="min-w-0 flex-1 space-y-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              <input
                ref={fileInputRef}
                type="file"
                accept="image/jpeg,image/png,image/webp"
                className="hidden"
                onChange={(e) => onCoverPick(e.target.files?.[0])}
              />
              <button
                type="button"
                onClick={() => fileInputRef.current?.click()}
                className="melo-pressable inline-flex items-center gap-1 rounded border px-2 py-1 text-[11px] font-medium hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <ImagePlus className="h-3 w-3" />
                <span>{coverDataUrl ? '重选封面' : '上传新封面'}</span>
              </button>
              {coverDataUrl && (
                <button
                  type="button"
                  onClick={onClearCover}
                  className="rounded px-1.5 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  清除（{coverFileName}）
                </button>
              )}
            </div>
            <div
              className="text-[10.5px]"
              style={{ color: 'var(--text-muted)' }}
            >
              封面落盘：{coverDest.label}
            </div>
          </div>
        </div>

        <div className="space-y-1">
          <div className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
            本次封面保存策略
          </div>
          <div className="grid grid-cols-4 gap-1">
            {ASSET_TARGET_OPTIONS.map((opt) => {
              const active = coverTarget === opt.id
              const Icon = opt.icon
              return (
                <button
                  key={`cover-${opt.id}`}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onSelectCoverTarget(opt.id)}
                  className="melo-pressable flex items-center justify-center gap-1 rounded border py-1 text-[10.5px] font-medium"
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
                  }}
                >
                  <Icon className="h-3 w-3 shrink-0" />
                  <span className="truncate">{opt.label}</span>
                </button>
              )
            })}
          </div>
        </div>

        {coverDest.resolved === 'sidecar' && (
          <label className="flex items-center justify-between gap-2 text-[11px]">
            <span style={{ color: 'var(--text-muted)' }}>封面命名范围</span>
            <select
              value={coverScope}
              onChange={(e) =>
                onCoverScopeChange(e.target.value as SaveCoverScope)
              }
              className="h-7 rounded border px-2 text-[11px] outline-none"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="track">单曲同名 (&lt;曲名&gt;.jpg/png)</option>
              <option value="directory">目录封面 (cover.jpg/png)</option>
            </select>
          </label>
        )}
      </div>

      {/* 歌词编辑与独立保存策略 */}
      <div
        className="flex flex-1 flex-col gap-2 rounded-md border p-2.5"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="space-y-1">
          <div className="flex items-center justify-between gap-2 text-[10.5px]">
            <span style={{ color: 'var(--text-muted)' }}>本次歌词保存策略</span>
            <span style={{ color: 'var(--text-muted)' }}>
              歌词落盘：{lyricsDest.label}
            </span>
          </div>
          <div className="grid grid-cols-4 gap-1">
            {ASSET_TARGET_OPTIONS.map((opt) => {
              const active = lyricsTarget === opt.id
              const Icon = opt.icon
              return (
                <button
                  key={`lyrics-${opt.id}`}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onSelectLyricsTarget(opt.id)}
                  className="melo-pressable flex items-center justify-center gap-1 rounded border py-1 text-[10.5px] font-medium"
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
                  }}
                >
                  <Icon className="h-3 w-3 shrink-0" />
                  <span className="truncate">{opt.label}</span>
                </button>
              )
            })}
          </div>
        </div>

        {lyricsDest.resolved === 'sidecar' && (
          <label className="flex items-center justify-between gap-2 text-[11px]">
            <span style={{ color: 'var(--text-muted)' }}>歌词文件格式</span>
            <select
              value={lyricsFormat}
              onChange={(e) => onLyricsFormatChange(e.target.value)}
              className="h-7 rounded border px-2 text-[11px] outline-none"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              {LYRICS_FORMAT_OPTIONS.map((opt) => (
                <option key={opt.value} value={opt.value}>
                  {opt.label}
                </option>
              ))}
            </select>
          </label>
        )}

        <label className="flex flex-1 flex-col gap-1">
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            歌词正文（支持 LRC / TTML / QRC / YRC / ESLRC 逐字歌词）
          </span>
          <textarea
            value={lyrics}
            onChange={(e) => onLyricsChange(e.target.value)}
            rows={6}
            placeholder="粘贴 LRC、TTML、QRC、YRC 或纯文本歌词…"
            className="font-mono-num min-h-[130px] flex-1 rounded-md border p-2.5 text-[11.5px] outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>
      </div>
    </section>
  )
}
