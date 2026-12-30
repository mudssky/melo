import { Download, Eye, EyeOff, RefreshCw, Search, X } from 'lucide-react'
import type { DuplicateMatchKind, DuplicatesReport } from './duplicatesUtils'

export type MatchFilterValue = 'all' | DuplicateMatchKind

interface DuplicatesFilterBarProps {
  report?: DuplicatesReport | null
  matchFilter: MatchFilterValue
  onChangeMatchFilter: (next: MatchFilterValue) => void
  similarityPct: number
  onChangeSimilarityPct: (next: number) => void
  onCommitSimilarityPct: () => void
  crossAlbumCount: number
  diffArtistCount: number
  hideCrossAlbum: boolean
  onToggleHideCrossAlbum: () => void
  hideDifferentArtist: boolean
  onToggleHideDifferentArtist: () => void
  searchKeyword: string
  onChangeSearchKeyword: (next: string) => void
  includeDismissed: boolean
  onToggleIncludeDismissed: () => void
  duplicatesFetching: boolean
  onRefetch: () => void
  onExport: (format: 'csv' | 'json') => void
}

/**
 * 查重筛选、相似度阈值滑块与导出工具栏：
 * - 左侧提供重复命中类型筛选、75%~95% 相似度阈值滑块及跨专辑/不同艺人快速隐藏开关；
 * - 右侧提供关键词搜索、已忽略分组显隐、手动刷新与 CSV/JSON 导出按钮。
 */
export function DuplicatesFilterBar({
  report,
  matchFilter,
  onChangeMatchFilter,
  similarityPct,
  onChangeSimilarityPct,
  onCommitSimilarityPct,
  crossAlbumCount,
  diffArtistCount,
  hideCrossAlbum,
  onToggleHideCrossAlbum,
  hideDifferentArtist,
  onToggleHideDifferentArtist,
  searchKeyword,
  onChangeSearchKeyword,
  includeDismissed,
  onToggleIncludeDismissed,
  duplicatesFetching,
  onRefetch,
  onExport,
}: DuplicatesFilterBarProps) {
  return (
    <div
      className="flex flex-wrap items-center justify-between gap-3 rounded-xl border px-3.5 py-2.5"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center gap-2">
        <fieldset
          aria-label="重复类型筛选"
          className="inline-flex items-center rounded-md border p-0.5"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {(
            [
              ['all', `全部 (${report?.total_groups ?? 0})`],
              ['acoustic', `跨格式 (${report?.acoustic_groups ?? 0})`],
              ['exact_hash', `完全一致 (${report?.exact_hash_groups ?? 0})`],
              ['acoustid', `AcoustID (${report?.acoustid_groups ?? 0})`],
            ] as const
          ).map(([val, label]) => {
            const active = matchFilter === val
            return (
              <button
                key={val}
                type="button"
                aria-pressed={active}
                onClick={() => onChangeMatchFilter(val)}
                className="rounded px-2.5 py-1 text-xs transition"
                style={{
                  background: active ? 'var(--accent-soft)' : 'transparent',
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                  fontWeight: active ? 500 : 400,
                }}
              >
                {label}
              </button>
            )
          })}
        </fieldset>

        <label className="inline-flex items-center gap-2 text-xs">
          <span style={{ color: 'var(--text-secondary)' }}>相似度阈值</span>
          <input
            type="range"
            min={75}
            max={95}
            step={1}
            value={similarityPct}
            onChange={(e) => onChangeSimilarityPct(Number(e.target.value))}
            onPointerUp={onCommitSimilarityPct}
            onTouchEnd={onCommitSimilarityPct}
            onBlur={onCommitSimilarityPct}
            onKeyUp={onCommitSimilarityPct}
            aria-label="声学指纹相似度阈值"
            title="拖动完成后松手生效"
            className="w-24 accent-[var(--accent-primary)]"
          />
          <span className="font-mono-num w-9 font-medium">
            {similarityPct}%
          </span>
        </label>

        {crossAlbumCount > 0 && (
          <button
            type="button"
            aria-pressed={hideCrossAlbum}
            onClick={onToggleHideCrossAlbum}
            className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs transition hover:bg-[var(--bg-hover)]"
            style={{
              background: hideCrossAlbum ? 'var(--accent-soft)' : 'transparent',
              borderColor: hideCrossAlbum
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
              color: hideCrossAlbum
                ? 'var(--accent-primary)'
                : 'var(--text-secondary)',
            }}
          >
            <span>隐藏跨专辑 ({crossAlbumCount})</span>
          </button>
        )}

        {diffArtistCount > 0 && (
          <button
            type="button"
            aria-pressed={hideDifferentArtist}
            onClick={onToggleHideDifferentArtist}
            className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs transition hover:bg-[var(--bg-hover)]"
            style={{
              background: hideDifferentArtist
                ? 'var(--accent-soft)'
                : 'transparent',
              borderColor: hideDifferentArtist
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
              color: hideDifferentArtist
                ? 'var(--accent-primary)'
                : 'var(--text-secondary)',
            }}
          >
            <span>隐藏不同艺人 ({diffArtistCount})</span>
          </button>
        )}
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <div className="relative flex items-center">
          <Search
            className="pointer-events-none absolute left-2 h-3.5 w-3.5"
            style={{ color: 'var(--text-muted)' }}
          />
          <input
            type="search"
            value={searchKeyword}
            onChange={(e) => onChangeSearchKeyword(e.target.value)}
            placeholder="筛选歌名、艺人或路径…"
            aria-label="筛选重复曲目"
            className="h-7 w-44 rounded-md border pr-6 pl-7 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          {searchKeyword && (
            <button
              type="button"
              aria-label="清空重复筛选"
              onClick={() => onChangeSearchKeyword('')}
              className="absolute right-1.5 rounded p-0.5 hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-muted)' }}
            >
              <X className="h-3 w-3" />
            </button>
          )}
        </div>

        <button
          type="button"
          onClick={onToggleIncludeDismissed}
          className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs transition hover:bg-[var(--bg-hover)]"
          style={{
            background: includeDismissed ? 'var(--accent-soft)' : 'transparent',
            borderColor: includeDismissed
              ? 'var(--accent-primary)'
              : 'var(--border-subtle)',
            color: includeDismissed
              ? 'var(--accent-primary)'
              : 'var(--text-secondary)',
          }}
        >
          {includeDismissed ? (
            <Eye className="h-3.5 w-3.5" />
          ) : (
            <EyeOff className="h-3.5 w-3.5" />
          )}
          <span>已忽略 ({report?.dismissed_pairs_count ?? 0})</span>
        </button>

        <button
          type="button"
          onClick={onRefetch}
          disabled={duplicatesFetching}
          className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <RefreshCw
            className={`h-3 w-3 ${duplicatesFetching ? 'animate-spin' : ''}`}
          />
          <span>刷新</span>
        </button>

        <button
          type="button"
          onClick={() => onExport('csv')}
          className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <Download className="h-3 w-3" />
          <span>导出 CSV</span>
        </button>

        <button
          type="button"
          onClick={() => onExport('json')}
          className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <Download className="h-3 w-3" />
          <span>JSON</span>
        </button>
      </div>
    </div>
  )
}
