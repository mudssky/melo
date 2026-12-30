import { formatDuration } from '../../lib/format'
import {
  type EnrichedSongQueryResponse,
  formatTotalMinutes,
  SORT_OPTIONS,
} from './smartPlaylistCatalog'
import { describeBpmFeel } from './smartQueryBuilder'

interface SmartPlaylistPreviewPaneProps {
  preview: EnrichedSongQueryResponse | undefined
  previewFetching: boolean
  sortOptionId: string
  onSortOptionIdChange: (id: string) => void
  onPlayPreviewItem: (index: number) => void
}

/**
 * 智能拉歌单构造器右栏：实时命中统计（曲数 / 预计总时长 / 平均节奏体感）与试听预览列表。
 */
export function SmartPlaylistPreviewPane({
  preview,
  previewFetching,
  sortOptionId,
  onSortOptionIdChange,
  onPlayPreviewItem,
}: SmartPlaylistPreviewPaneProps) {
  return (
    /* 右栏：实时命中预览 */
    <div className="flex min-h-0 flex-col gap-3 p-4 lg:overflow-hidden">
      <div className="grid shrink-0 grid-cols-3 gap-2">
        <div
          className="rounded-lg border p-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            实时命中曲目
          </div>
          <div
            className="mt-0.5 text-lg font-bold"
            style={{ color: 'var(--accent-primary)' }}
          >
            {preview?.total ?? 0}
          </div>
        </div>
        <div
          className="rounded-lg border p-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            预计总时长
          </div>
          <div className="mt-0.5 text-lg font-bold">
            {formatTotalMinutes(preview?.total_duration_seconds ?? 0)}
          </div>
        </div>
        <div
          className="rounded-lg border p-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            平均节奏体感
          </div>
          <div className="mt-0.5 text-sm font-bold">
            {describeBpmFeel(preview?.average_bpm)}
          </div>
        </div>
      </div>

      <div className="flex shrink-0 items-center justify-between gap-2 text-xs">
        <span style={{ color: 'var(--text-secondary)' }}>
          {previewFetching ? '正在实时检索…' : '命中曲目预览（点击试听）'}
        </span>
        <select
          aria-label="预览排序方式"
          value={sortOptionId}
          onChange={(e) => onSortOptionIdChange(e.target.value)}
          className="h-7 rounded-md border px-2 text-[11px]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          {SORT_OPTIONS.map((opt) => (
            <option key={opt.id} value={opt.id}>
              {opt.label}
            </option>
          ))}
        </select>
      </div>

      <div
        className="min-h-[260px] flex-1 divide-y overflow-y-auto rounded-xl border"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {!preview || preview.items.length === 0 ? (
          <div
            className="p-8 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            当前条件组合下暂无命中曲目，试试放宽节奏范围或减少标签限制。
          </div>
        ) : (
          preview.items.map((item, idx) => (
            <button
              key={item.id}
              type="button"
              onClick={() => onPlayPreviewItem(idx)}
              className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left transition hover:bg-[var(--bg-hover)]"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <div className="min-w-0 flex-1">
                <div className="truncate text-xs font-medium">{item.title}</div>
                <div
                  className="mt-0.5 flex flex-wrap items-center gap-1 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  <span className="truncate">
                    {item.artist || '未知艺人'}
                    {item.grouping ? ` · ${item.grouping}` : ''}
                  </span>
                  {item.tags.slice(0, 3).map((tg) => (
                    <span
                      key={tg}
                      className="rounded-full px-1.5 py-0 text-[10px]"
                      style={{
                        background: 'var(--bg-elevated)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      #{tg}
                    </span>
                  ))}
                </div>
              </div>
              <div
                className="flex shrink-0 items-center gap-2 font-mono text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                {item.bpm != null && item.bpm > 0 && (
                  <span>{item.bpm} BPM</span>
                )}
                {item.rating > 0 && (
                  <span>{(item.rating / 2).toFixed(1)}★</span>
                )}
                <span>{formatDuration(item.duration_seconds)}</span>
              </div>
            </button>
          ))
        )}
      </div>
    </div>
  )
}
