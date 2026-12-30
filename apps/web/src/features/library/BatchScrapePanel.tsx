import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, Loader2, Play, Search, Sparkles } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  bumpSongArtworkRevision,
  createApiClient,
  type ScrapeApplyFields,
  type ScrapeBatchPreviewItem,
  type ScrapeBatchSongSummary,
  unwrapApiData,
} from '../../api/client'
import { getErrorMessage } from '../../lib/format'
import { buildChosenLyricsPayload } from './TrackScrapeModal'

interface BatchScrapePanelProps {
  onNotify: (msg: string) => void
}

const MISSING_FIELD_LABELS: Record<string, string> = {
  artist: '艺人',
  album: '专辑',
  genre: '流派',
  year: '年份',
  track_number: '曲目号',
  cover: '封面',
  lyrics: '歌词',
}

/**
 * 批量缺失元数据、高清封面与逐字歌词补全队列面板（挂载于曲库维护弹窗）：
 * - 筛选缺封面 / 缺歌词 / 缺基础标签曲目；
 * - 限速并发生成每首歌的 `only_empty` Diff 预览；
 * - 逐曲安全写入（默认只填缺失项，严格遵循只读保护与 Overlay 策略）。
 *
 * # 参数
 * - `onNotify`：提示消息回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function BatchScrapePanel({ onNotify }: BatchScrapePanelProps) {
  const queryClient = useQueryClient()
  const [missingCover, setMissingCover] = useState(true)
  const [missingLyrics, setMissingLyrics] = useState(true)
  const [missingTags, setMissingTags] = useState(true)
  const [query, setQuery] = useState('')

  const [totalMatching, setTotalMatching] = useState(0)
  const [songs, setSongs] = useState<ScrapeBatchSongSummary[]>([])
  const [selectedIds, setSelectedIds] = useState<Set<number>>(new Set())

  const [previews, setPreviews] = useState<ScrapeBatchPreviewItem[]>([])
  const [checkedPreviewIds, setCheckedPreviewIds] = useState<Set<number>>(
    new Set(),
  )
  const [applyProgress, setApplyProgress] = useState<{
    done: number
    total: number
  } | null>(null)

  const scanMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/batch/candidates', {
        body: {
          missing_cover: missingCover,
          missing_lyrics: missingLyrics,
          missing_tags: missingTags,
          query: query.trim() || null,
          limit: 50,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      setTotalMatching(data.total_matching)
      setSongs(data.items ?? [])
      setSelectedIds(
        new Set((data.items ?? []).slice(0, 15).map((s) => s.song_id)),
      )
      setPreviews([])
      setCheckedPreviewIds(new Set())
    },
    onError: (err) => {
      onNotify(`扫描缺失曲目失败：${getErrorMessage(err)}`)
    },
  })

  const { mutate: triggerScan } = scanMutation
  const didInitialScanRef = useRef(false)
  useEffect(() => {
    if (didInitialScanRef.current) return
    didInitialScanRef.current = true
    triggerScan()
  }, [triggerScan])

  const previewMutation = useMutation({
    mutationFn: async () => {
      const ids = Array.from(selectedIds)
      if (ids.length === 0) throw new Error('请先勾选需要匹配的曲目')
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/batch/preview', {
        body: {
          song_ids: ids,
          fetch_lyrics: true,
          fetch_cover: true,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      const items = data.items ?? []
      setPreviews(items)
      setCheckedPreviewIds(
        new Set(
          items
            .filter(
              (item) =>
                item.best_candidate != null &&
                item.would_fill_fields.length > 0,
            )
            .map((item) => item.song_id),
        ),
      )
      onNotify(
        `已完成 ${items.length} 首曲目匹配预览，命中可补全项 ${items.filter((i) => i.would_fill_fields.length > 0).length} 首`,
      )
    },
    onError: (err) => {
      onNotify(`批量匹配预览失败：${getErrorMessage(err)}`)
    },
  })

  const applyMutation = useMutation({
    mutationFn: async () => {
      const targets = previews.filter(
        (item) =>
          checkedPreviewIds.has(item.song_id) && item.best_candidate != null,
      )
      if (targets.length === 0) {
        throw new Error('没有已勾选且包含可补全字段的曲目')
      }
      setApplyProgress({ done: 0, total: targets.length })
      const api = createApiClient()
      let succeeded = 0
      let failed = 0
      let coverChanged = false

      for (const item of targets) {
        const cand = item.best_candidate
        if (!cand) continue
        const fields: ScrapeApplyFields = {
          artist: cand.artist ?? null,
          album: cand.album ?? null,
          album_artist: cand.album_artist ?? null,
          genre: cand.genre ?? null,
          year: cand.year ?? null,
          track_number: cand.track_number ?? null,
          disc_number: cand.disc_number ?? null,
          bpm: cand.bpm ?? null,
          language: cand.language ?? null,
          grouping: cand.grouping ?? null,
          composer: cand.composer ?? null,
          lyricist: cand.lyricist ?? null,
          arranger: cand.arranger ?? null,
          comment: cand.comment ?? null,
        }
        const lyricsPayload = buildChosenLyricsPayload(
          item.best_lyrics ?? null,
          cand.lyrics_lrc,
          true,
        )
        try {
          const resp = await api.POST('/api/plugins/scrape/apply', {
            body: {
              song_id: item.song_id,
              mode: 'only_empty',
              fields,
              apply_cover: Boolean(
                item.cover_preview_data_url || cand.cover_url,
              ),
              cover_plugin_id: cand.plugin_id,
              cover_url: cand.cover_url ?? null,
              cover_data_url: item.cover_preview_data_url ?? null,
              apply_lyrics: Boolean(lyricsPayload?.text),
              lyrics_text: lyricsPayload?.text ?? null,
              lyrics_format: lyricsPayload?.format ?? 'lrc',
              allow_overlay_fallback: true,
            },
          })
          const res = unwrapApiData(resp)
          if (res.cover_saved) coverChanged = true
          succeeded += 1
        } catch {
          failed += 1
        }
        setApplyProgress((prev) =>
          prev ? { ...prev, done: prev.done + 1 } : null,
        )
      }
      return { succeeded, failed, coverChanged }
    },
    onSuccess: ({ succeeded, failed, coverChanged }) => {
      setApplyProgress(null)
      if (coverChanged) bumpSongArtworkRevision()
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-albums'] })
      onNotify(
        `✓ 批量补全完成：成功 ${succeeded} 首${failed > 0 ? `，失败 ${failed} 首` : ''}（仅填写缺失项）`,
      )
      scanMutation.mutate()
    },
    onError: (err) => {
      setApplyProgress(null)
      onNotify(`批量补全失败：${getErrorMessage(err)}`)
    },
  })

  const toggleSong = (id: number) => {
    setSelectedIds((prev) => {
      const next = new Set(prev)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      return next
    })
  }

  return (
    <div className="space-y-4">
      {/* Filter Bar */}
      <div
        className="rounded-xl border p-3.5"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex flex-wrap items-center gap-3 text-xs">
            <label className="inline-flex cursor-pointer items-center gap-1.5">
              <input
                type="checkbox"
                checked={missingCover}
                onChange={(e) => setMissingCover(e.target.checked)}
                className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
              />
              <span>缺封面</span>
            </label>
            <label className="inline-flex cursor-pointer items-center gap-1.5">
              <input
                type="checkbox"
                checked={missingLyrics}
                onChange={(e) => setMissingLyrics(e.target.checked)}
                className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
              />
              <span>缺歌词</span>
            </label>
            <label className="inline-flex cursor-pointer items-center gap-1.5">
              <input
                type="checkbox"
                checked={missingTags}
                onChange={(e) => setMissingTags(e.target.checked)}
                className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
              />
              <span>缺基础标签</span>
            </label>
          </div>

          <div className="flex items-center gap-2">
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="按标题/艺人筛选…"
              className="h-8 w-44 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            <button
              type="button"
              disabled={scanMutation.isPending}
              onClick={() => scanMutation.mutate()}
              className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              {scanMutation.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Search className="h-3.5 w-3.5" />
              )}
              扫描缺失曲目
            </button>
          </div>
        </div>
      </div>

      {/* Missing Songs Selection */}
      {previews.length === 0 ? (
        <div
          className="rounded-xl border p-3.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-2.5 flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-medium">
              待补全曲目（显示 {songs.length} / 共 {totalMatching} 首，已选{' '}
              {selectedIds.size} 首）
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={() =>
                  setSelectedIds(new Set(songs.map((s) => s.song_id)))
                }
                className="text-[11px] hover:underline"
                style={{ color: 'var(--accent-primary)' }}
              >
                全选当前页
              </button>
              <button
                type="button"
                onClick={() => setSelectedIds(new Set())}
                className="text-[11px] hover:underline"
                style={{ color: 'var(--text-secondary)' }}
              >
                清空选择
              </button>
              <button
                type="button"
                disabled={selectedIds.size === 0 || previewMutation.isPending}
                onClick={() => previewMutation.mutate()}
                className="inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                {previewMutation.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Sparkles className="h-3.5 w-3.5" />
                )}
                {previewMutation.isPending
                  ? '正在并发匹配预览…'
                  : `批量匹配预览 (${selectedIds.size})`}
              </button>
            </div>
          </div>

          {songs.length === 0 ? (
            <div
              className="py-10 text-center text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              太棒了！当前筛选条件下没有缺失元数据、封面或歌词的曲目。
            </div>
          ) : (
            <div className="max-h-[42vh] space-y-1.5 overflow-y-auto pr-1">
              {songs.map((song) => (
                <label
                  key={song.song_id}
                  className="flex cursor-pointer items-center justify-between gap-3 rounded-lg border px-3 py-2 text-xs"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <input
                      type="checkbox"
                      checked={selectedIds.has(song.song_id)}
                      onChange={() => toggleSong(song.song_id)}
                      className="h-3.5 w-3.5 shrink-0 accent-[var(--accent-primary)]"
                    />
                    <div className="min-w-0">
                      <div className="truncate font-medium">{song.title}</div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {song.artist || '未知艺人'}
                        {song.album ? ` · ${song.album}` : ''}
                      </div>
                    </div>
                  </div>
                  <div className="flex shrink-0 flex-wrap items-center gap-1">
                    {song.missing_cover && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'rgba(245, 158, 11, 0.14)',
                          color: '#d97706',
                        }}
                      >
                        缺封面
                      </span>
                    )}
                    {song.missing_lyrics && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'rgba(99, 102, 241, 0.14)',
                          color: '#6366f1',
                        }}
                      >
                        缺歌词
                      </span>
                    )}
                    {song.missing_tag_fields.length > 0 && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-surface)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        缺{' '}
                        {song.missing_tag_fields
                          .map((f) => MISSING_FIELD_LABELS[f] ?? f)
                          .join('/')}
                      </span>
                    )}
                  </div>
                </label>
              ))}
            </div>
          )}
        </div>
      ) : (
        /* Diff Preview & Safe Apply */
        <div
          className="rounded-xl border p-3.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs font-medium">
              批量匹配 Diff 预览（安全模式：仅补全缺失字段，绝不覆盖已有值）
            </div>
            <div className="flex items-center gap-2">
              <button
                type="button"
                disabled={applyMutation.isPending}
                onClick={() => setPreviews([])}
                className="h-8 rounded-md border px-3 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                返回重选
              </button>
              <button
                type="button"
                disabled={
                  checkedPreviewIds.size === 0 || applyMutation.isPending
                }
                onClick={() => applyMutation.mutate()}
                className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                {applyMutation.isPending ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Play className="h-3.5 w-3.5" />
                )}
                {applyProgress
                  ? `补全中 (${applyProgress.done}/${applyProgress.total})…`
                  : `安全补全已勾选 (${checkedPreviewIds.size})`}
              </button>
            </div>
          </div>

          <div className="max-h-[44vh] space-y-2 overflow-y-auto pr-1">
            {previews.map((item) => {
              const canApply =
                item.best_candidate != null && item.would_fill_fields.length > 0
              const checked = checkedPreviewIds.has(item.song_id)
              return (
                <label
                  key={item.song_id}
                  className={`flex items-center justify-between gap-3 rounded-lg border p-2.5 text-xs ${canApply ? 'cursor-pointer' : 'opacity-65'}`}
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex min-w-0 items-center gap-2.5">
                    <input
                      type="checkbox"
                      disabled={!canApply}
                      checked={checked}
                      onChange={() => {
                        setCheckedPreviewIds((prev) => {
                          const next = new Set(prev)
                          if (next.has(item.song_id)) next.delete(item.song_id)
                          else next.add(item.song_id)
                          return next
                        })
                      }}
                      className="h-3.5 w-3.5 shrink-0 accent-[var(--accent-primary)]"
                    />
                    {item.cover_preview_data_url ? (
                      <img
                        src={item.cover_preview_data_url}
                        alt=""
                        className="h-10 w-10 shrink-0 rounded object-cover"
                      />
                    ) : null}
                    <div className="min-w-0">
                      <div className="truncate font-medium">
                        {item.title}
                        {item.best_candidate ? (
                          <span
                            className="ml-2 text-[11px] font-normal"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            → {item.best_candidate.plugin_name} (
                            {Math.round(item.best_candidate.match_score * 100)}
                            %)
                          </span>
                        ) : null}
                      </div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {item.error
                          ? `未命中：${item.error}`
                          : item.would_fill_fields.length > 0
                            ? `将补全：${item.would_fill_fields.map((f) => MISSING_FIELD_LABELS[f] ?? f).join('、')}`
                            : '当前曲目无缺失项需要补全'}
                      </div>
                    </div>
                  </div>
                  {canApply && (
                    <CheckCircle2
                      className="h-4 w-4 shrink-0"
                      style={{
                        color: checked ? '#10b981' : 'var(--text-muted)',
                      }}
                    />
                  )}
                </label>
              )
            })}
          </div>
        </div>
      )}
    </div>
  )
}
