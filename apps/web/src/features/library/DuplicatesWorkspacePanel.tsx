import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, ChevronLeft, ChevronRight, Lock } from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { usePlayerStore } from '../player/playerStore'
import { DuplicateGroupCard } from './DuplicateGroupCard'
import {
  DuplicatesFilterBar,
  type MatchFilterValue,
} from './DuplicatesFilterBar'
import {
  analyzeDuplicateGroupContext,
  buildDuplicatesCsv,
  buildDuplicatesJson,
  computeCoveragePercent,
  DEFAULT_DUPLICATE_SIMILARITY_PCT,
  type DuplicateGroup,
  type DuplicateTrackItem,
  downloadTextFile,
  filterDuplicateGroups,
} from './duplicatesUtils'
import { FingerprintCoverageCard } from './FingerprintCoverageCard'
import { LandmarkIndexCard } from './LandmarkIndexCard'

/** 单页展示的最大重复分组卡片数，避免大曲库一次平铺数百张卡片撑爆 DOM。 */
const DUPLICATES_PAGE_SIZE = 20

interface DuplicatesWorkspacePanelProps {
  onNotify: (msg: string) => void
  /** 可选回调：从只读提示一键切换到「目录与扫描」页解锁写回。 */
  onOpenRootsTab?: () => void
  compact?: boolean
}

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
  const [page, setPage] = useState(1)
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
    setPage(1)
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

  const handleChangePrimaryMergeTarget = useCallback(
    (groupId: string, songId: number) => {
      setPrimaryMergeTargetByGroup((prev) => ({
        ...prev,
        [groupId]: songId,
      }))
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

  const totalPages = Math.max(
    1,
    Math.ceil(filteredGroups.length / DUPLICATES_PAGE_SIZE),
  )
  const safePage = Math.min(page, totalPages)
  const pageStartIdx = (safePage - 1) * DUPLICATES_PAGE_SIZE
  const visibleGroups = useMemo(
    () =>
      filteredGroups.slice(pageStartIdx, pageStartIdx + DUPLICATES_PAGE_SIZE),
    [filteredGroups, pageStartIdx],
  )

  return (
    <div className={compact ? 'space-y-3' : 'space-y-4'}>
      {/* 1. 声学指纹覆盖率与后台按需计算卡片 */}
      <FingerprintCoverageCard
        coverage={coverage}
        job={job}
        isRunning={isRunning}
        statusLoading={statusLoading}
        coveragePct={coveragePct}
        jobPct={jobPct}
        pendingCount={pendingCount}
        startPending={startComputeMutation.isPending}
        cancelPending={cancelComputeMutation.isPending}
        onStartCompute={(force) => startComputeMutation.mutate(force)}
        onCancelCompute={() => cancelComputeMutation.mutate()}
      />

      {/* 1B. 离线听歌识曲 Landmark 星座图索引卡片 */}
      <LandmarkIndexCard onNotify={onNotify} />

      {/* 2. 查重筛选与导出工具栏 */}
      <DuplicatesFilterBar
        report={duplicatesReport}
        matchFilter={matchFilter}
        onChangeMatchFilter={(next) => {
          setMatchFilter(next)
          setPage(1)
        }}
        similarityPct={similarityPct}
        onChangeSimilarityPct={setSimilarityPct}
        onCommitSimilarityPct={commitSimilarityPct}
        crossAlbumCount={contextStats.crossAlbumCount}
        diffArtistCount={contextStats.diffArtistCount}
        hideCrossAlbum={hideCrossAlbum}
        onToggleHideCrossAlbum={() => {
          setHideCrossAlbum((prev) => !prev)
          setPage(1)
        }}
        hideDifferentArtist={hideDifferentArtist}
        onToggleHideDifferentArtist={() => {
          setHideDifferentArtist((prev) => !prev)
          setPage(1)
        }}
        searchKeyword={searchKeyword}
        onChangeSearchKeyword={(next) => {
          setSearchKeyword(next)
          setPage(1)
        }}
        includeDismissed={includeDismissed}
        onToggleIncludeDismissed={() => {
          setIncludeDismissed((prev) => !prev)
          setPage(1)
        }}
        duplicatesFetching={duplicatesFetching}
        onRefetch={() => void refetchDuplicates()}
        onExport={handleExport}
      />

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

          {visibleGroups.map((group) => (
            <DuplicateGroupCard
              key={group.group_id}
              group={group}
              selectedKeepIds={selectedKeepsByGroup[group.group_id]}
              primaryMergeTargetId={primaryMergeTargetByGroup[group.group_id]}
              currentTrackId={currentTrackId}
              isPlaying={isPlaying}
              isConfirming={confirmGroupId === group.group_id}
              mergeMetadata={mergeMetadata}
              dismissKeptPairs={dismissKeptPairs}
              dismissPending={dismissMutation.isPending}
              undismissPending={undismissMutation.isPending}
              resolvePending={resolveMutation.isPending}
              onToggleKeepTrack={handleToggleKeepTrack}
              onPreviewPlay={handlePreviewPlay}
              onCopyPath={(path) => {
                void handleCopyPath(path)
              }}
              onDismiss={(input) => dismissMutation.mutate(input)}
              onUndismiss={(songIds) => undismissMutation.mutate(songIds)}
              onStartConfirm={setConfirmGroupId}
              onCancelConfirm={() => setConfirmGroupId(null)}
              onChangeMergeMetadata={setMergeMetadata}
              onChangePrimaryMergeTarget={handleChangePrimaryMergeTarget}
              onChangeDismissKeptPairs={setDismissKeptPairs}
              onResolve={(input) => resolveMutation.mutate(input)}
            />
          ))}

          {totalPages > 1 && (
            <div
              className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3.5 py-2 text-xs"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <span className="font-mono-num">
                显示第 {pageStartIdx + 1}–
                {Math.min(
                  pageStartIdx + DUPLICATES_PAGE_SIZE,
                  filteredGroups.length,
                )}{' '}
                组，共 {filteredGroups.length} 组
              </span>
              <div className="flex items-center gap-1.5">
                <button
                  type="button"
                  disabled={safePage <= 1}
                  onClick={() => setPage((p) => Math.max(1, p - 1))}
                  className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs transition hover:bg-[var(--bg-hover)] disabled:opacity-40"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <ChevronLeft className="h-3.5 w-3.5" />
                  <span>上一页</span>
                </button>
                <span className="font-mono-num px-1.5 text-[11px]">
                  {safePage} / {totalPages}
                </span>
                <button
                  type="button"
                  disabled={safePage >= totalPages}
                  onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
                  className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs transition hover:bg-[var(--bg-hover)] disabled:opacity-40"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <span>下一页</span>
                  <ChevronRight className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
