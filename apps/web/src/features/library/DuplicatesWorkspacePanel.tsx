import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  CheckCircle2,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileAudio,
  Fingerprint,
  Heart,
  Lock,
  Pause,
  Play,
  RefreshCw,
  Search,
  ShieldCheck,
  Sparkles,
  Square,
  Star,
  Trash2,
  Undo2,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { formatDuration } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import {
  analyzeDuplicateGroupContext,
  buildDuplicatesCsv,
  buildDuplicatesJson,
  computeCoveragePercent,
  DEFAULT_DUPLICATE_SIMILARITY_PCT,
  type DuplicateGroup,
  type DuplicateMatchKind,
  type DuplicateTrackItem,
  downloadTextFile,
  filterDuplicateGroups,
  formatAudioSpecBadge,
  getDuplicateMatchMeta,
} from './duplicatesUtils'
import { LandmarkIndexCard } from './LandmarkIndexCard'

interface DuplicatesWorkspacePanelProps {
  onNotify: (msg: string) => void
  /** 可选回调：从只读提示一键切换到「目录与扫描」页解锁写回。 */
  onOpenRootsTab?: () => void
  compact?: boolean
}

type MatchFilterValue = 'all' | DuplicateMatchKind

function duplicateTrackToPlayable(track: DuplicateTrackItem) {
  return {
    id: track.song_id,
    title: track.title,
    artist: track.artist || '未知艺人',
    duration_seconds: track.duration_seconds ?? null,
    lyrics_source_kind: track.has_lyrics ? 'embedded' : 'none',
    is_favorite: track.is_favorite,
    rating: track.rating,
  }
}

/**
 * 声学指纹管理与跨格式查重工作台：
 * - 展示曲库声学指纹覆盖率（标签免费提取 / 本地计算 / 待补算 / 过期），支持后台低优先级按需计算与随时取消；
 * - 综合 `audio_hash`、`ACOUSTID_ID` 与 Chromaprint 跨格式声学指纹展示重复曲目分组，支持 75%~95% 阈值滑块即时重筛；
 * - 每组自动标注「推荐保留」版本，支持一键试听 AB 对比、复制路径、导出 CSV/JSON、标记「非重复（忽略）」；
 * - 严守只读保护分级：只读曲库引导复制/导出或前往解锁；非只读曲库解锁「移入隔离回收站 + 自动合并收藏/评分/歌单/听歌记录」。
 *
 * # 参数
 * - `onNotify`：通知回调
 * - `onOpenRootsTab`：可选跳转到「目录与扫描」标签页的回调
 * - `compact`：是否紧凑弹窗模式
 *
 * # 返回值
 * - `JSX.Element`
 */
export function DuplicatesWorkspacePanel({
  onNotify,
  onOpenRootsTab,
  compact = false,
}: DuplicatesWorkspacePanelProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const currentTrackId = usePlayerStore(
    (s) => s.tracks[s.currentIndex]?.id ?? null,
  )
  const isPlaying = usePlayerStore((s) => s.isPlaying)

  const [similarityPct, setSimilarityPct] = useState(
    DEFAULT_DUPLICATE_SIMILARITY_PCT,
  )
  const [appliedSimilarityPct, setAppliedSimilarityPct] = useState(
    DEFAULT_DUPLICATE_SIMILARITY_PCT,
  )
  const [matchFilter, setMatchFilter] = useState<MatchFilterValue>('all')
  const [hideCrossAlbum, setHideCrossAlbum] = useState(false)
  const [hideDifferentArtist, setHideDifferentArtist] = useState(false)
  const [searchKeyword, setSearchKeyword] = useState('')
  const [includeDismissed, setIncludeDismissed] = useState(false)
  const [selectedKeepsByGroup, setSelectedKeepsByGroup] = useState<
    Record<string, number[]>
  >({})
  const [primaryMergeTargetByGroup, setPrimaryMergeTargetByGroup] = useState<
    Record<string, number>
  >({})
  const [confirmGroupId, setConfirmGroupId] = useState<string | null>(null)
  const [mergeMetadata, setMergeMetadata] = useState(true)
  const [dismissKeptPairs, setDismissKeptPairs] = useState(true)
  const wasRunningRef = useRef(false)

  // 滑块仅在拖动松手或键盘确认后才提交查询，避免拖动过程中反复触发请求
  const commitSimilarityPct = useCallback(() => {
    setAppliedSimilarityPct((prev) =>
      prev === similarityPct ? prev : similarityPct,
    )
  }, [similarityPct])

  const { data: statusData, isLoading: statusLoading } = useQuery({
    queryKey: ['library-fingerprint-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/fingerprints/status')
      return unwrapApiData(resp)
    },
    refetchInterval: (query) => (query.state.data?.running ? 1000 : false),
  })

  // 后台指纹计算从运行态结束时，自动刷新查重结果
  useEffect(() => {
    const running = Boolean(statusData?.running)
    if (wasRunningRef.current && !running) {
      void queryClient.invalidateQueries({ queryKey: ['library-duplicates'] })
      if (statusData?.job?.status === 'completed') {
        onNotify(
          `声学指纹计算完成：新增 ${statusData.job.computed} 首，跳过 ${statusData.job.skipped} 首`,
        )
      }
    }
    wasRunningRef.current = running
  }, [statusData?.running, statusData?.job, queryClient, onNotify])

  const minSimilarity = appliedSimilarityPct / 100
  const {
    data: duplicatesReport,
    isLoading: duplicatesLoading,
    isFetching: duplicatesFetching,
    refetch: refetchDuplicates,
  } = useQuery({
    queryKey: ['library-duplicates', minSimilarity, includeDismissed],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/duplicates', {
        params: {
          query: {
            min_similarity: minSimilarity,
            include_dismissed: includeDismissed,
          },
        },
      })
      return unwrapApiData(resp)
    },
  })

  const startComputeMutation = useMutation({
    mutationFn: async (force: boolean) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/fingerprints/compute', {
        body: { force },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (_data, force) => {
      void queryClient.invalidateQueries({
        queryKey: ['library-fingerprint-status'],
      })
      onNotify(
        force
          ? '已启动后台全量声学指纹重算（只读打开原文件，不改写音频）'
          : '已启动后台声学指纹补算（低优先级，不影响听歌）',
      )
    },
    onError: (err) => {
      onNotify(
        `启动指纹计算失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const cancelComputeMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/fingerprints/cancel')
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({
        queryKey: ['library-fingerprint-status'],
      })
      onNotify(
        res.cancelled
          ? '已请求停止后台声学指纹计算'
          : '当前没有运行中的计算任务',
      )
    },
  })

  const dismissMutation = useMutation({
    mutationFn: async (input: { songIds: number[]; reason?: string }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/duplicates/dismiss', {
        body: { song_ids: input.songIds, reason: input.reason },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      setConfirmGroupId(null)
      void queryClient.invalidateQueries({ queryKey: ['library-duplicates'] })
      onNotify('已标记为「非重复」，后续查重将自动忽略该组合')
    },
    onError: (err) => {
      onNotify(`忽略失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const undismissMutation = useMutation({
    mutationFn: async (songIds: number[]) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/duplicates/undismiss', {
        body: { song_ids: songIds },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['library-duplicates'] })
      onNotify('已撤销忽略标记，该组已恢复查重提醒')
    },
    onError: (err) => {
      onNotify(
        `撤销忽略失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const resolveMutation = useMutation({
    mutationFn: async (input: {
      keepSongId: number
      keptSongIds: number[]
      removeSongIds: number[]
      mergeMetadata: boolean
      dismissKeptPairs: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/library/duplicates/resolve', {
        body: {
          keep_song_id: input.keepSongId,
          kept_song_ids: input.keptSongIds,
          remove_song_ids: input.removeSongIds,
          merge_metadata: input.mergeMetadata,
          dismiss_kept_pairs: input.dismissKeptPairs,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setConfirmGroupId(null)
      void queryClient.invalidateQueries({ queryKey: ['library-duplicates'] })
      void queryClient.invalidateQueries({
        queryKey: ['library-fingerprint-status'],
      })
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      const notes: string[] = []
      if (res.moved_playlist_items > 0) {
        notes.push(`迁移歌单条目 ${res.moved_playlist_items} 条`)
      }
      if (res.moved_play_events > 0) {
        notes.push(`迁移听歌记录 ${res.moved_play_events} 条`)
      }
      if (res.dismissed_kept_pairs > 0) {
        notes.push('共同保留版本已标记免打扰')
      }
      const suffix = notes.length > 0 ? `（${notes.join('，')}）` : ''
      onNotify(`✓ 已将 ${res.trashed_count} 首副本移入隔离回收站${suffix}`)
    },
    onError: (err) => {
      onNotify(`清理失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const handlePreviewPlay = useCallback(
    (group: DuplicateGroup, track: DuplicateTrackItem) => {
      if (currentTrackId === track.song_id) {
        void togglePlay()
        return
      }
      const list = group.tracks.map(duplicateTrackToPlayable)
      const idx = group.tracks.findIndex((t) => t.song_id === track.song_id)
      playFromList(list, Math.max(0, idx), `查重试听 · ${track.title}`)
    },
    [currentTrackId, playFromList, togglePlay],
  )

  const handleCopyPath = useCallback(
    async (path: string) => {
      try {
        await navigator.clipboard.writeText(path)
        onNotify(`已复制路径：${path}`)
      } catch {
        onNotify('复制失败，请手动选中路径复制')
      }
    },
    [onNotify],
  )

  const handleExport = useCallback(
    (format: 'csv' | 'json') => {
      if (!duplicatesReport || duplicatesReport.groups.length === 0) {
        onNotify('当前没有可导出的重复曲目分组')
        return
      }
      const stamp = new Date().toISOString().slice(0, 10)
      if (format === 'csv') {
        downloadTextFile(
          `melo-duplicates-${stamp}.csv`,
          buildDuplicatesCsv(duplicatesReport),
          'text/csv;charset=utf-8',
        )
      } else {
        downloadTextFile(
          `melo-duplicates-${stamp}.json`,
          buildDuplicatesJson(duplicatesReport),
          'application/json;charset=utf-8',
        )
      }
      onNotify(
        `已导出 ${duplicatesReport.total_groups} 组重复曲目清单（${format.toUpperCase()}）`,
      )
    },
    [duplicatesReport, onNotify],
  )

  const coverage = statusData?.coverage
  const job = statusData?.job
  const isRunning = Boolean(statusData?.running)
  const coveragePct = computeCoveragePercent(coverage)
  const jobPct = useMemo(() => {
    if (!job || job.total <= 0) return 0
    return Math.min(100, Math.round((job.processed / job.total) * 100))
  }, [job])

  const pendingCount =
    (coverage?.missing_songs ?? 0) + (coverage?.stale_songs ?? 0)

  const contextStats = useMemo(() => {
    let crossAlbumCount = 0
    let diffArtistCount = 0
    for (const group of duplicatesReport?.groups ?? []) {
      const ctx = analyzeDuplicateGroupContext(group)
      if (ctx.isCrossAlbum) crossAlbumCount += 1
      if (ctx.isDifferentArtist) diffArtistCount += 1
    }
    return { crossAlbumCount, diffArtistCount }
  }, [duplicatesReport?.groups])

  const filteredGroups = useMemo(
    () =>
      filterDuplicateGroups(duplicatesReport?.groups ?? [], searchKeyword, {
        matchKind: matchFilter,
        hideCrossAlbum,
        hideDifferentArtist,
      }),
    [
      duplicatesReport?.groups,
      searchKeyword,
      matchFilter,
      hideCrossAlbum,
      hideDifferentArtist,
    ],
  )

  const handleToggleKeepTrack = useCallback(
    (group: DuplicateGroup, songId: number) => {
      setSelectedKeepsByGroup((prev) => {
        const current = prev[group.group_id] ?? [group.recommended_keep_song_id]
        const exists = current.includes(songId)
        const next = exists
          ? current.filter((id) => id !== songId)
          : [...current, songId]
        return {
          ...prev,
          [group.group_id]: next,
        }
      })
    },
    [],
  )

  const anyVisibleReadOnly = useMemo(
    () =>
      filteredGroups.some(
        (group) =>
          !group.dismissed && group.tracks.some((track) => track.read_only),
      ),
    [filteredGroups],
  )

  return (
    <div className={compact ? 'space-y-3' : 'space-y-4'}>
      {/* 1. 声学指纹覆盖率与后台按需计算卡片 */}
      <div
        className="rounded-xl border p-4"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div className="min-w-0 flex-1">
            <div className="flex items-center gap-2">
              <Fingerprint
                className="h-4 w-4 shrink-0"
                style={{ color: 'var(--accent-primary)' }}
              />
              <h3 className="text-sm font-semibold">声学指纹与跨格式查重</h3>
              <span
                className="inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px]"
                style={{
                  background: 'rgba(16, 185, 129, 0.12)',
                  color: '#059669',
                }}
              >
                <ShieldCheck className="h-3 w-3" />
                只读安全 · 仅写 SQLite
              </span>
            </div>
            <p
              className="mt-1 text-xs"
              style={{ color: 'var(--text-secondary)' }}
            >
              基于纯 Rust Chromaprint 频谱特征识别跨格式同曲（如 FLAC 与 MP3
              320k）；补算时优先极速同步音频内嵌 ACOUSTID
              标签，缺失曲目再只读解码计算，绝不改写原文件。
            </p>
          </div>

          <div className="flex shrink-0 flex-wrap items-center gap-2">
            {isRunning ? (
              <button
                type="button"
                disabled={cancelComputeMutation.isPending}
                onClick={() => cancelComputeMutation.mutate()}
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium"
                style={{
                  borderColor: 'rgba(239, 68, 68, 0.45)',
                  background: 'rgba(239, 68, 68, 0.08)',
                  color: '#dc2626',
                }}
              >
                <Square className="h-3 w-3 fill-current" />
                <span>停止计算</span>
              </button>
            ) : (
              <>
                <button
                  type="button"
                  disabled={
                    startComputeMutation.isPending ||
                    (coverage != null && pendingCount === 0)
                  }
                  onClick={() => startComputeMutation.mutate(false)}
                  className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                  style={{
                    background: 'var(--accent-primary)',
                    color: '#fff',
                  }}
                >
                  <Sparkles className="h-3.5 w-3.5" />
                  <span>
                    {pendingCount > 0
                      ? `补算缺失指纹（${pendingCount}）`
                      : '指纹已全部就绪'}
                  </span>
                </button>
                <button
                  type="button"
                  disabled={
                    startComputeMutation.isPending ||
                    (coverage?.total_songs ?? 0) === 0
                  }
                  onClick={() => startComputeMutation.mutate(true)}
                  title="忽略音频内嵌 ACOUSTID 标签，对全库音频重新只读解码计算声学指纹"
                  className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-45"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  <RefreshCw className="h-3.5 w-3.5" />
                  <span>强制解码重算</span>
                </button>
              </>
            )}
          </div>
        </div>

        {/* 覆盖率进度与分项统计 */}
        <div className="mt-3 space-y-2">
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
            <span style={{ color: 'var(--text-secondary)' }}>
              {statusLoading
                ? '正在读取指纹覆盖统计…'
                : `声学指纹覆盖率：${coverage?.fingerprinted_songs ?? 0} / ${coverage?.total_songs ?? 0} 首（${coveragePct}%）`}
            </span>
            <div
              className="font-mono-num flex flex-wrap items-center gap-3 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              <span>标签提取 {coverage?.tag_source_songs ?? 0}</span>
              <span>本地计算 {coverage?.computed_source_songs ?? 0}</span>
              <span>待补算 {coverage?.missing_songs ?? 0}</span>
              {(coverage?.stale_songs ?? 0) > 0 && (
                <span style={{ color: '#d97706' }}>
                  已变更待刷新 {coverage?.stale_songs}
                </span>
              )}
            </div>
          </div>

          <div
            className="h-1.5 w-full overflow-hidden rounded-full"
            style={{ background: 'var(--bg-elevated)' }}
          >
            <div
              className="h-full rounded-full transition-all duration-300"
              style={{
                width: `${coveragePct}%`,
                background: 'var(--accent-primary)',
              }}
            />
          </div>
        </div>

        {/* 后台计算实时进度条 */}
        {job && (isRunning || job.status !== 'idle') && (
          <div
            className="mt-3 rounded-lg border px-3 py-2 text-xs"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-2">
                {isRunning ? (
                  <RefreshCw
                    className="h-3.5 w-3.5 shrink-0 animate-spin"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                ) : (
                  <CheckCircle2
                    className="h-3.5 w-3.5 shrink-0"
                    style={{
                      color:
                        job.status === 'failed'
                          ? '#dc2626'
                          : 'var(--accent-primary)',
                    }}
                  />
                )}
                <span className="truncate font-medium">
                  {isRunning
                    ? `后台计算中 ${job.processed}/${job.total}（${jobPct}%）${job.current_title ? ` · ${job.current_title}` : ''}`
                    : job.status === 'cancelled'
                      ? `上次计算已中止：已完成 ${job.computed} 首，跳过 ${job.skipped} 首`
                      : job.status === 'failed'
                        ? `计算异常：${job.last_error ?? '未知错误'}`
                        : `最近一次计算完成：新增 ${job.computed} 首 · 跳过 ${job.skipped} 首 · 失败 ${job.failed} 首`}
                </span>
              </div>
              <span
                className="font-mono-num shrink-0 text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                {(job.elapsed_ms / 1000).toFixed(1)}s
              </span>
            </div>
            {isRunning && job.total > 0 && (
              <div
                className="mt-2 h-1 w-full overflow-hidden rounded-full"
                style={{ background: 'var(--bg-elevated)' }}
              >
                <div
                  className="h-full rounded-full transition-all duration-300"
                  style={{
                    width: `${jobPct}%`,
                    background: 'var(--accent-primary)',
                  }}
                />
              </div>
            )}
          </div>
        )}
      </div>

      {/* 1B. 离线听歌识曲 Landmark 星座图索引卡片 */}
      <LandmarkIndexCard onNotify={onNotify} />

      {/* 2. 查重筛选与导出工具栏 */}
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
                ['all', `全部 (${duplicatesReport?.total_groups ?? 0})`],
                [
                  'acoustic',
                  `跨格式 (${duplicatesReport?.acoustic_groups ?? 0})`,
                ],
                [
                  'exact_hash',
                  `完全一致 (${duplicatesReport?.exact_hash_groups ?? 0})`,
                ],
                [
                  'acoustid',
                  `AcoustID (${duplicatesReport?.acoustid_groups ?? 0})`,
                ],
              ] as const
            ).map(([val, label]) => {
              const active = matchFilter === val
              return (
                <button
                  key={val}
                  type="button"
                  aria-pressed={active}
                  onClick={() => setMatchFilter(val)}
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
              onChange={(e) => setSimilarityPct(Number(e.target.value))}
              onPointerUp={commitSimilarityPct}
              onTouchEnd={commitSimilarityPct}
              onBlur={commitSimilarityPct}
              onKeyUp={commitSimilarityPct}
              aria-label="声学指纹相似度阈值"
              title="拖动完成后松手生效"
              className="w-24 accent-[var(--accent-primary)]"
            />
            <span className="font-mono-num w-9 font-medium">
              {similarityPct}%
            </span>
          </label>

          {contextStats.crossAlbumCount > 0 && (
            <button
              type="button"
              aria-pressed={hideCrossAlbum}
              onClick={() => setHideCrossAlbum((prev) => !prev)}
              className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs transition hover:bg-[var(--bg-hover)]"
              style={{
                background: hideCrossAlbum
                  ? 'var(--accent-soft)'
                  : 'transparent',
                borderColor: hideCrossAlbum
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: hideCrossAlbum
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              <span>隐藏跨专辑 ({contextStats.crossAlbumCount})</span>
            </button>
          )}

          {contextStats.diffArtistCount > 0 && (
            <button
              type="button"
              aria-pressed={hideDifferentArtist}
              onClick={() => setHideDifferentArtist((prev) => !prev)}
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
              <span>隐藏不同艺人 ({contextStats.diffArtistCount})</span>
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
              onChange={(e) => setSearchKeyword(e.target.value)}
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
                onClick={() => setSearchKeyword('')}
                className="absolute right-1.5 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>

          <button
            type="button"
            onClick={() => setIncludeDismissed((prev) => !prev)}
            className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs transition hover:bg-[var(--bg-hover)]"
            style={{
              background: includeDismissed
                ? 'var(--accent-soft)'
                : 'transparent',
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
            <span>已忽略 ({duplicatesReport?.dismissed_pairs_count ?? 0})</span>
          </button>

          <button
            type="button"
            onClick={() => void refetchDuplicates()}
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
            onClick={() => handleExport('csv')}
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
            onClick={() => handleExport('json')}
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

      {/* 3. 重复曲目分组卡片列表 */}
      {duplicatesLoading ? (
        <div
          className="rounded-xl border py-12 text-center text-xs"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          正在分析曲库重复曲目…
        </div>
      ) : filteredGroups.length === 0 ? (
        <div
          className="rounded-xl border px-4 py-10 text-center"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <CheckCircle2
            className="mx-auto h-7 w-7 opacity-70"
            style={{ color: 'var(--accent-primary)' }}
          />
          <div className="mt-2 text-sm font-medium">
            {searchKeyword.trim()
              ? `没有匹配「${searchKeyword.trim()}」的重复曲目组`
              : `当前阈值（≥ ${appliedSimilarityPct}%）下未发现重复曲目`}
          </div>
          <p className="mt-1 text-xs" style={{ color: 'var(--text-muted)' }}>
            {searchKeyword.trim()
              ? '尝试清空或更换筛选关键词。'
              : pendingCount > 0
                ? `曲库还有 ${pendingCount} 首尚未建立声学指纹，点击上方「补算缺失指纹」后即可检出 FLAC / MP3 跨格式重复。`
                : '曲库整理得很干净，也可以适当调低相似度阈值复查相近版本。'}
          </p>
        </div>
      ) : (
        <div className="space-y-3">
          {/* 顶部全局只读提示横幅（替代每张卡片重复展示，大幅减小视觉冗余） */}
          {anyVisibleReadOnly && (
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3.5 py-2 text-xs"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <span
                className="inline-flex items-center gap-1.5 text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Lock className="h-3.5 w-3.5 shrink-0 opacity-75" />
                <span>
                  部分或全部重复曲目位于只读保护曲库：当前支持试听对比、复制路径、标记非重复与导出清单；解锁写回后可一键安全移入隔离回收站。
                </span>
              </span>
              {onOpenRootsTab && (
                <button
                  type="button"
                  onClick={onOpenRootsTab}
                  className="shrink-0 text-xs font-medium hover:underline"
                  style={{ color: 'var(--accent-primary)' }}
                >
                  前往目录管理解锁 →
                </button>
              )}
            </div>
          )}

          {filteredGroups.map((group) => {
            const badge = getDuplicateMatchMeta(
              group.match_kind,
              group.similarity,
            )
            const ctx = analyzeDuplicateGroupContext(group)
            const keptIdsRaw = selectedKeepsByGroup[group.group_id] ?? [
              group.recommended_keep_song_id,
            ]
            const keptSet = new Set(keptIdsRaw)
            const keptTracks = group.tracks.filter((t) =>
              keptSet.has(t.song_id),
            )
            const keptIds = keptTracks.map((t) => t.song_id)
            const removeTargets = group.tracks.filter(
              (t) => !keptSet.has(t.song_id),
            )
            const primaryKeepId =
              primaryMergeTargetByGroup[group.group_id] &&
              keptSet.has(primaryMergeTargetByGroup[group.group_id])
                ? primaryMergeTargetByGroup[group.group_id]
                : (keptIds[0] ?? group.recommended_keep_song_id)
            const hasReadOnlyTarget = removeTargets.some((t) => t.read_only)
            const groupSongIds = group.tracks.map((t) => t.song_id)
            const isConfirming = confirmGroupId === group.group_id
            const defaultDismissReason = ctx.isDifferentArtist
              ? '不同艺人版本（保留）'
              : ctx.isCrossAlbum
                ? '不同专辑同曲（共同保留）'
                : '用户确认为不同版本（非重复）'

            return (
              <div
                key={group.group_id}
                className="overflow-hidden rounded-xl border"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: group.dismissed
                    ? 'var(--border-subtle)'
                    : 'var(--border-strong)',
                  opacity: group.dismissed ? 0.78 : 1,
                }}
              >
                {/* 分组头 */}
                <div
                  className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2"
                  style={{
                    background: 'var(--bg-canvas)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="flex min-w-0 flex-wrap items-center gap-2">
                    <span
                      className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
                      style={{
                        background:
                          badge.tone === 'exact'
                            ? 'rgba(234, 179, 8, 0.16)'
                            : badge.tone === 'acoustid'
                              ? 'rgba(59, 130, 246, 0.14)'
                              : 'var(--accent-soft)',
                        color:
                          badge.tone === 'exact'
                            ? '#b45309'
                            : badge.tone === 'acoustid'
                              ? '#2563eb'
                              : 'var(--accent-primary)',
                      }}
                    >
                      {badge.label}
                    </span>
                    {ctx.isCrossAlbum && (
                      <span
                        title={`涉及多张专辑：${ctx.distinctAlbums.join(' / ')}`}
                        className="inline-flex items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                        style={{
                          background: 'rgba(99, 102, 241, 0.12)',
                          color: '#4f46e5',
                        }}
                      >
                        跨专辑
                      </span>
                    )}
                    {ctx.isDifferentArtist && (
                      <span
                        title={`涉及不同艺人（可能是翻唱或同伴奏版本）：${ctx.distinctArtists.join(' / ')}`}
                        className="inline-flex items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium"
                        style={{
                          background: 'rgba(244, 63, 94, 0.12)',
                          color: '#e11d48',
                        }}
                      >
                        不同艺人
                      </span>
                    )}
                    <span className="truncate text-xs font-semibold">
                      {group.tracks[0]?.title ?? '重复曲目组'}
                    </span>
                    <span
                      className="font-mono-num text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {group.tracks.length} 个版本 · 已选保留 {keptIds.length}{' '}
                      首
                    </span>
                    {group.dismissed && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-elevated)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        已忽略
                      </span>
                    )}
                  </div>

                  <div className="flex items-center gap-1.5">
                    {group.dismissed ? (
                      <button
                        type="button"
                        disabled={undismissMutation.isPending}
                        onClick={() => undismissMutation.mutate(groupSongIds)}
                        className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <Undo2 className="h-3 w-3" />
                        <span>撤销忽略</span>
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={dismissMutation.isPending}
                        onClick={() =>
                          dismissMutation.mutate({
                            songIds: groupSongIds,
                            reason: defaultDismissReason,
                          })
                        }
                        className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <EyeOff className="h-3 w-3" />
                        <span>全部保留（忽略）</span>
                      </button>
                    )}
                  </div>
                </div>

                {/* 组内曲目对比列表（多选复选框：勾选 = 保留，取消勾选 = 待移出） */}
                <div className="divide-y divide-[var(--border-subtle)]">
                  {group.tracks.map((track) => {
                    const isSelectedKeep = keptSet.has(track.song_id)
                    const isPlayingThis =
                      currentTrackId === track.song_id && isPlaying

                    return (
                      <div
                        key={track.song_id}
                        className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 text-xs transition"
                        style={{
                          background: isSelectedKeep
                            ? 'color-mix(in srgb, var(--accent-soft) 40%, transparent)'
                            : 'transparent',
                        }}
                      >
                        <div className="flex min-w-0 flex-1 items-start gap-2.5">
                          <input
                            type="checkbox"
                            checked={isSelectedKeep}
                            onChange={() =>
                              handleToggleKeepTrack(group, track.song_id)
                            }
                            aria-label={`保留 ${track.title}（${track.format ?? ''}）`}
                            title={
                              isSelectedKeep
                                ? '已选保留（取消勾选则移入回收站）'
                                : '未勾选（勾选可与其他版本共同保留）'
                            }
                            className="mt-1 accent-[var(--accent-primary)]"
                          />

                          <button
                            type="button"
                            onClick={() => handlePreviewPlay(group, track)}
                            title={isPlayingThis ? '暂停试听' : '试听该版本'}
                            aria-label={
                              isPlayingThis
                                ? `暂停试听 ${track.title}`
                                : `试听 ${track.title}`
                            }
                            className="melo-pressable mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border transition hover:border-[var(--accent-primary)]"
                            style={{
                              background: isPlayingThis
                                ? 'var(--accent-primary)'
                                : 'var(--bg-canvas)',
                              borderColor: isPlayingThis
                                ? 'var(--accent-primary)'
                                : 'var(--border-subtle)',
                              color: isPlayingThis
                                ? '#fff'
                                : 'var(--text-secondary)',
                            }}
                          >
                            {isPlayingThis ? (
                              <Pause className="h-3 w-3 fill-current" />
                            ) : (
                              <Play className="ml-0.5 h-3 w-3 fill-current" />
                            )}
                          </button>

                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-1.5">
                              <span className="truncate font-medium">
                                {track.title}
                              </span>
                              {track.recommended_keep && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                                  style={{
                                    background: 'rgba(16, 185, 129, 0.14)',
                                    color: '#059669',
                                  }}
                                >
                                  推荐保留
                                </span>
                              )}
                              {isSelectedKeep && !track.recommended_keep && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                                  style={{
                                    background: 'var(--accent-soft)',
                                    color: 'var(--accent-primary)',
                                  }}
                                >
                                  共同保留
                                </span>
                              )}
                              {!isSelectedKeep && !track.read_only && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px]"
                                  style={{
                                    background: 'rgba(239, 68, 68, 0.1)',
                                    color: '#dc2626',
                                  }}
                                >
                                  待移出
                                </span>
                              )}
                              {track.read_only && (
                                <span
                                  className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px]"
                                  style={{
                                    background: 'var(--bg-elevated)',
                                    color: 'var(--text-muted)',
                                  }}
                                >
                                  <Lock className="h-2.5 w-2.5" />
                                  只读
                                </span>
                              )}
                            </div>

                            <div
                              className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]"
                              style={{ color: 'var(--text-secondary)' }}
                            >
                              <span>{track.artist || '未知艺人'}</span>
                              {track.album && <span>· {track.album}</span>}
                              {track.duration_seconds != null && (
                                <span className="font-mono-num">
                                  · {formatDuration(track.duration_seconds)}
                                </span>
                              )}
                            </div>

                            <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px]">
                              <span
                                className="font-mono-num inline-flex items-center gap-1 rounded px-1.5 py-0.5"
                                style={{
                                  background: 'var(--bg-elevated)',
                                  color: 'var(--text-primary)',
                                }}
                              >
                                <FileAudio className="h-3 w-3 opacity-70" />
                                {formatAudioSpecBadge(track)}
                              </span>
                              {track.has_embedded_artwork && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px]"
                                  style={{
                                    background: 'var(--bg-elevated)',
                                    color: 'var(--text-muted)',
                                  }}
                                >
                                  封面
                                </span>
                              )}
                              {track.has_lyrics && (
                                <span
                                  className="rounded px-1.5 py-0.5 text-[10px]"
                                  style={{
                                    background: 'var(--bg-elevated)',
                                    color: 'var(--text-muted)',
                                  }}
                                >
                                  歌词
                                </span>
                              )}
                              {track.is_favorite && (
                                <span className="inline-flex items-center gap-0.5 text-[#e5486d]">
                                  <Heart className="h-3 w-3 fill-current" />
                                  已喜欢
                                </span>
                              )}
                              {track.rating > 0 && (
                                <span className="inline-flex items-center gap-0.5 text-amber-500">
                                  <Star className="h-3 w-3 fill-current" />
                                  {(track.rating / 2).toFixed(1)}
                                </span>
                              )}
                              {track.play_count > 0 && (
                                <span
                                  className="font-mono-num"
                                  style={{ color: 'var(--text-muted)' }}
                                >
                                  播 {track.play_count} 次
                                </span>
                              )}
                            </div>

                            <div
                              className="mt-1 flex items-center gap-1.5 text-[11px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              <span className="truncate font-mono">
                                {track.relative_path || track.path}
                              </span>
                              <button
                                type="button"
                                onClick={() => void handleCopyPath(track.path)}
                                title="复制完整路径"
                                aria-label={`复制路径 ${track.path}`}
                                className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                              >
                                <Copy className="h-3 w-3" />
                              </button>
                            </div>
                          </div>
                        </div>
                      </div>
                    )
                  })}
                </div>

                {/* 分组底部安全处置条：支持全选保留（免打扰）、多选保留部分移出、以及 0 选保护 */}
                {!group.dismissed &&
                  (removeTargets.length === 0 ||
                    keptIds.length === 0 ||
                    !hasReadOnlyTarget) && (
                    <div
                      className="flex flex-wrap items-center justify-between gap-2 border-t px-3.5 py-2 text-xs"
                      style={{
                        background: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      {keptIds.length === 0 ? (
                        <span className="text-[11px] text-amber-600 dark:text-amber-400">
                          请至少勾选保留 1 首曲目，再执行清理。
                        </span>
                      ) : removeTargets.length === 0 ? (
                        <>
                          <span
                            className="text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            已全部勾选保留（共 {keptIds.length}{' '}
                            首）：不会移出任何文件，可直接记为非重复免打扰。
                          </span>
                          <button
                            type="button"
                            disabled={dismissMutation.isPending}
                            onClick={() =>
                              dismissMutation.mutate({
                                songIds: groupSongIds,
                                reason: defaultDismissReason,
                              })
                            }
                            className="melo-pressable inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--accent-primary)',
                              background: 'var(--accent-soft)',
                              color: 'var(--accent-primary)',
                            }}
                          >
                            <CheckCircle2 className="h-3.5 w-3.5" />
                            <span>全部保留（标记为非重复）</span>
                          </button>
                        </>
                      ) : isConfirming ? (
                        <div className="flex w-full flex-col gap-2">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="font-medium text-amber-600 dark:text-amber-400">
                              确认保留 {keptIds.length} 首，将未勾选的{' '}
                              {removeTargets.length} 首移入隔离回收站？
                            </span>
                            <div className="flex items-center gap-2">
                              <button
                                type="button"
                                onClick={() => setConfirmGroupId(null)}
                                className="rounded-md border px-2.5 py-1 text-xs hover:bg-[var(--bg-hover)]"
                                style={{
                                  borderColor: 'var(--border-subtle)',
                                  color: 'var(--text-secondary)',
                                }}
                              >
                                取消
                              </button>
                              <button
                                type="button"
                                disabled={resolveMutation.isPending}
                                onClick={() =>
                                  resolveMutation.mutate({
                                    keepSongId: primaryKeepId,
                                    keptSongIds: keptIds,
                                    removeSongIds: removeTargets.map(
                                      (t) => t.song_id,
                                    ),
                                    mergeMetadata,
                                    dismissKeptPairs,
                                  })
                                }
                                className="melo-pressable inline-flex items-center gap-1 rounded-md px-3 py-1 text-xs font-medium text-white disabled:opacity-50"
                                style={{ background: '#dc2626' }}
                              >
                                <Trash2 className="h-3.5 w-3.5" />
                                <span>确认移入回收站</span>
                              </button>
                            </div>
                          </div>

                          <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[11px]">
                            <label className="inline-flex items-center gap-1.5">
                              <input
                                type="checkbox"
                                checked={mergeMetadata}
                                onChange={(e) =>
                                  setMergeMetadata(e.target.checked)
                                }
                                className="accent-[var(--accent-primary)]"
                              />
                              <span>
                                自动合并收藏、评分、歌单引用与听歌记录
                              </span>
                            </label>

                            {keptTracks.length >= 2 && mergeMetadata && (
                              <label className="inline-flex items-center gap-1.5">
                                <span style={{ color: 'var(--text-muted)' }}>
                                  合并至
                                </span>
                                <select
                                  value={primaryKeepId}
                                  onChange={(e) =>
                                    setPrimaryMergeTargetByGroup((prev) => ({
                                      ...prev,
                                      [group.group_id]: Number(e.target.value),
                                    }))
                                  }
                                  className="h-6 rounded border px-1.5 text-[11px] outline-none"
                                  style={{
                                    background: 'var(--bg-surface)',
                                    borderColor: 'var(--border-subtle)',
                                    color: 'var(--text-primary)',
                                  }}
                                >
                                  {keptTracks.map((t) => (
                                    <option key={t.song_id} value={t.song_id}>
                                      #{t.song_id} {t.album || t.title}（
                                      {t.format?.toUpperCase() || 'AUDIO'}）
                                    </option>
                                  ))}
                                </select>
                              </label>
                            )}

                            {keptTracks.length >= 2 && (
                              <label className="inline-flex items-center gap-1.5">
                                <input
                                  type="checkbox"
                                  checked={dismissKeptPairs}
                                  onChange={(e) =>
                                    setDismissKeptPairs(e.target.checked)
                                  }
                                  className="accent-[var(--accent-primary)]"
                                />
                                <span>
                                  将共同保留的 {keptTracks.length}{' '}
                                  首自动标记为非重复
                                </span>
                              </label>
                            )}
                          </div>
                        </div>
                      ) : (
                        <>
                          <span
                            className="text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            已选保留 {keptIds.length} 首，其余{' '}
                            {removeTargets.length}{' '}
                            首可安全移入隔离回收站（不永久删除，支持自动合并歌单与听歌记录）。
                          </span>
                          <button
                            type="button"
                            onClick={() => setConfirmGroupId(group.group_id)}
                            className="melo-pressable inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium hover:bg-red-500/10"
                            style={{
                              borderColor: 'rgba(220, 38, 38, 0.35)',
                              color: '#dc2626',
                            }}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            <span>归并并移入回收站</span>
                          </button>
                        </>
                      )}
                    </div>
                  )}
              </div>
            )
          })}
        </div>
      )}
    </div>
  )
}
