import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  Check,
  Eye,
  Image as ImageIcon,
  Loader2,
  Maximize2,
  Music2,
  Save,
  Search,
  Sparkles,
  Tag,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  bumpSongArtworkRevision,
  createApiClient,
  type PluginLyricsCandidate,
  type ScrapeApplyFields,
  type ScrapeMetadataItem,
  type ScrapePluginError,
  type ScrapeResolveResponse,
  unwrapApiData,
} from '../../api/client'
import { ModalShell } from '../../components/MotionPrimitives'
import { formatDuration, getErrorMessage } from '../../lib/format'
import {
  type ScrapePreviewPlaybackSnapshot,
  usePlayerStore,
} from '../player/playerStore'
import {
  type ScrapePreviewDraft,
  useScrapePreviewStore,
} from '../player/scrapePreviewStore'
import { useSongArtworkRevision } from '../player/useSongArtworkRevision'
import {
  buildScrapeCandidateKey,
  formatLyricsBadge,
  loadScrapePreloadCount,
  SCRAPE_PRELOAD_OPTIONS,
  saveScrapePreloadCount,
} from '../plugins/scrapePrefs'
import {
  type CoverLightboxFocus,
  CoverLightboxModal,
  ReadableLyricsPreview,
} from './ScrapePreviewWidgets'
import type { TagEditTarget } from './tagEditorPolicy'

export interface TrackScrapeCurrentValues {
  songId: number
  title: string
  artist: string
  album: string
  genre: string
  year: string
  bpm: string
  language: string
  grouping: string
  composer: string
  lyricist: string
  arranger: string
  comment: string
  lyrics: string
  durationSeconds?: number | null
  hasCover?: boolean
}

export interface TrackScrapeFormFill {
  title?: string
  artist?: string
  album?: string
  genre?: string
  year?: string
  bpm?: string
  language?: string
  grouping?: string
  composer?: string
  lyricist?: string
  arranger?: string
  comment?: string
  coverDataUrl?: string
  lyricsText?: string
  lyricsFormat?: string
}

interface TrackScrapeModalProps {
  open: boolean
  current: TrackScrapeCurrentValues | null
  onClose: () => void
  onFillForm?: (fill: TrackScrapeFormFill) => void
  onOpenTagEditor?: () => void
  onSavedDirectly: () => void
  onNotify: (msg: string) => void
}

type DiffFieldKey =
  | 'title'
  | 'artist'
  | 'album'
  | 'genre'
  | 'year'
  | 'bpm'
  | 'language'
  | 'grouping'
  | 'composer'
  | 'lyricist'
  | 'arranger'
  | 'comment'

const DIFF_FIELD_META: { key: DiffFieldKey; label: string }[] = [
  { key: 'title', label: '标题' },
  { key: 'artist', label: '艺人' },
  { key: 'album', label: '专辑' },
  { key: 'genre', label: '流派' },
  { key: 'year', label: '年份' },
  { key: 'bpm', label: 'BPM' },
  { key: 'language', label: '语言' },
  { key: 'grouping', label: '分组' },
  { key: 'composer', label: '作曲' },
  { key: 'lyricist', label: '作词' },
  { key: 'arranger', label: '编曲' },
  { key: 'comment', label: '备注' },
]

function extractCandidateField(
  item: ScrapeMetadataItem,
  key: DiffFieldKey,
): string {
  switch (key) {
    case 'title':
      return item.title?.trim() ?? ''
    case 'artist':
      return item.artist?.trim() ?? ''
    case 'album':
      return item.album?.trim() ?? ''
    case 'genre':
      return item.genre?.trim() ?? ''
    case 'year':
      return item.year && item.year > 0 ? String(item.year) : ''
    case 'bpm':
      return item.bpm && item.bpm > 0 ? String(item.bpm) : ''
    case 'language':
      return item.language?.trim() ?? ''
    case 'grouping':
      return item.grouping?.trim() ?? ''
    case 'composer':
      return item.composer?.trim() ?? ''
    case 'lyricist':
      return item.lyricist?.trim() ?? ''
    case 'arranger':
      return item.arranger?.trim() ?? ''
    case 'comment':
      return item.comment?.trim() ?? ''
  }
}

/** 构造最终写入的歌词正文与格式（优先逐字歌词，按需附加译文行）。 */
export function buildChosenLyricsPayload(
  cand: PluginLyricsCandidate | null,
  fallbackLrc: string | null | undefined,
  includeTranslation: boolean,
): { text: string; format: string; badge: string } | null {
  if (cand) {
    const primary =
      cand.verbatim_lyrics?.trim() ||
      cand.synced_lyrics?.trim() ||
      cand.plain_lyrics?.trim() ||
      ''
    if (!primary) return null
    const translation = includeTranslation
      ? (cand.translated_lyrics?.trim() ?? '')
      : ''
    const text = translation ? `${primary}\n${translation}` : primary
    const format = cand.verbatim_lyrics?.trim()
      ? (cand.format?.toLowerCase() ?? 'lrc')
      : cand.synced_lyrics?.trim()
        ? 'lrc'
        : 'txt'
    const badge = cand.verbatim_lyrics?.trim()
      ? `逐字 ${format.toUpperCase()}`
      : cand.synced_lyrics?.trim()
        ? '同步 LRC'
        : '纯文本'
    return { text, format, badge }
  }
  const fb = fallbackLrc?.trim() ?? ''
  if (!fb) return null
  return { text: fb, format: 'lrc', badge: '同步 LRC' }
}

/**
 * 单曲一站式多源元数据、高清封面与逐字歌词聚合刮削工作台弹窗。
 *
 * # 参数
 * - `open`：是否打开弹窗
 * - `current`：当前歌曲已有字段快照
 * - `onClose`：关闭弹窗回调
 * - `onFillForm`：回填到外层 `TagEditorDrawer` 编辑表单
 * - `onSavedDirectly`：直接保存成功后的刷新回调
 * - `onNotify`：提示消息回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TrackScrapeModal({
  open,
  current,
  onClose,
  onFillForm,
  onOpenTagEditor,
  onSavedDirectly,
  onNotify,
}: TrackScrapeModalProps) {
  const queryClient = useQueryClient()
  const [queryTitle, setQueryTitle] = useState('')
  const [queryArtist, setQueryArtist] = useState('')
  const [queryAlbum, setQueryAlbum] = useState('')

  const [candidates, setCandidates] = useState<ScrapeMetadataItem[]>([])
  const [searchErrors, setSearchErrors] = useState<ScrapePluginError[]>([])
  const [selectedIdx, setSelectedIdx] = useState<number>(0)
  const [resolved, setResolved] = useState<ScrapeResolveResponse | null>(null)
  const [resolveCache, setResolveCache] = useState<
    Record<string, ScrapeResolveResponse>
  >({})
  const [preloadingKeys, setPreloadingKeys] = useState<Record<string, boolean>>(
    {},
  )
  const [preloadCount, setPreloadCount] = useState<number>(() =>
    loadScrapePreloadCount(),
  )
  const [lyricsOverridePlugin, setLyricsOverridePlugin] = useState<string>('')
  const [includeTranslation, setIncludeTranslation] = useState(true)

  const searchEpochRef = useRef(0)
  const resolveCacheRef = useRef(resolveCache)
  resolveCacheRef.current = resolveCache
  const preloadingKeysRef = useRef(preloadingKeys)
  preloadingKeysRef.current = preloadingKeys

  const [checkedFields, setCheckedFields] = useState<Record<string, boolean>>(
    {},
  )
  const [applyCover, setApplyCover] = useState(false)
  const [applyLyrics, setApplyLyrics] = useState(false)

  const [coverLightboxFocus, setCoverLightboxFocus] =
    useState<CoverLightboxFocus | null>(null)
  const [currentCoverFailed, setCurrentCoverFailed] = useState(false)
  const [currentCoverDim, setCurrentCoverDim] = useState<{
    width: number
    height: number
  } | null>(null)
  const [isLivePreviewing, setIsLivePreviewing] = useState(false)
  const previewSnapshotRef = useRef<ScrapePreviewPlaybackSnapshot | null>(null)

  const playerTracks = usePlayerStore((s) => s.tracks)
  const playerCurrentIndex = usePlayerStore((s) => s.currentIndex)
  const playerCurrentTrack =
    playerCurrentIndex >= 0 && playerCurrentIndex < playerTracks.length
      ? playerTracks[playerCurrentIndex]
      : null
  const isScrapingCurrentPlayingTrack =
    current != null && playerCurrentTrack?.id === current.songId
  const livePositionSeconds = usePlayerStore((s) =>
    open && !isLivePreviewing && isScrapingCurrentPlayingTrack
      ? s.positionSeconds
      : 0,
  )
  const seekTo = usePlayerStore((s) => s.seekTo)
  const artworkRev = useSongArtworkRevision(current?.songId ?? null)
  const currentCoverFullUrl = useMemo(() => {
    if (!current) return null
    void artworkRev
    return buildSongArtworkUrl(current.songId, 'full')
  }, [current, artworkRev])

  useEffect(() => {
    void current?.songId
    void artworkRev
    setCurrentCoverFailed(false)
    setCurrentCoverDim(null)
  }, [current?.songId, artworkRev])

  const { data: pluginList } = useQuery({
    queryKey: ['plugins-list'],
    enabled: open,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/plugins')
      return unwrapApiData(resp)
    },
  })

  const enabledLyricsPlugins = useMemo(
    () =>
      (pluginList?.plugins ?? []).filter(
        (p) => p.enabled !== false && p.capabilities.includes('lyrics'),
      ),
    [pluginList],
  )

  const resolveMutation = useMutation({
    mutationFn: async (params: {
      item: ScrapeMetadataItem
      cacheKey?: string
      lyricsPluginId?: string
      fetchCover?: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/resolve', {
        body: {
          plugin_id: params.item.plugin_id,
          external_id: params.item.external_id ?? null,
          title: params.item.title || queryTitle.trim() || current?.title || '',
          artist: params.item.artist ?? (queryArtist.trim() || null),
          album: params.item.album ?? (queryAlbum.trim() || null),
          duration_seconds:
            params.item.duration_seconds ?? current?.durationSeconds ?? null,
          cover_url: params.item.cover_url ?? null,
          fetch_cover: params.fetchCover ?? true,
          lyrics_plugin_id: params.lyricsPluginId || null,
          prefer_verbatim: true,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data, vars) => {
      setResolved((prev) =>
        vars.fetchCover === false && prev
          ? {
              ...prev,
              lyrics_candidates: data.lyrics_candidates,
              selected_lyrics_plugin_id: data.selected_lyrics_plugin_id,
              errors: data.errors,
            }
          : data,
      )
      if (vars.cacheKey && vars.fetchCover !== false && !vars.lyricsPluginId) {
        const key = vars.cacheKey
        setResolveCache((prev) => ({ ...prev, [key]: data }))
      }
      if (vars.fetchCover !== false) {
        const hasNewCover = Boolean(data.cover_preview_data_url)
        setApplyCover(hasNewCover && !current?.hasCover)
      }
      const hasNewLyrics =
        (data.lyrics_candidates?.length ?? 0) > 0 ||
        Boolean(vars.item.lyrics_lrc?.trim())
      setApplyLyrics(hasNewLyrics && !current?.lyrics.trim())
    },
    onError: (err) => {
      onNotify(`解析候选详情失败：${getErrorMessage(err)}`)
    },
  })

  const applyResolvedChecks = useCallback(
    (item: ScrapeMetadataItem, data: ScrapeResolveResponse) => {
      const hasNewCover = Boolean(data.cover_preview_data_url)
      setApplyCover(hasNewCover && !current?.hasCover)
      const hasNewLyrics =
        (data.lyrics_candidates?.length ?? 0) > 0 ||
        Boolean(item.lyrics_lrc?.trim())
      setApplyLyrics(hasNewLyrics && !current?.lyrics.trim())
    },
    [current],
  )

  const initFieldChecksForCandidate = useCallback(
    (item: ScrapeMetadataItem, mode: 'missing' | 'all') => {
      if (!current) return
      const next: Record<string, boolean> = {}
      for (const { key } of DIFF_FIELD_META) {
        const candVal = extractCandidateField(item, key)
        if (!candVal) {
          next[key] = false
          continue
        }
        const curVal = current[key].trim()
        next[key] = mode === 'all' ? candVal !== curVal : curVal.length === 0
      }
      setCheckedFields(next)
    },
    [current],
  )

  const selectCandidate = useCallback(
    (idx: number, list: ScrapeMetadataItem[]) => {
      setSelectedIdx(idx)
      setLyricsOverridePlugin('')
      const item = list[idx]
      if (!item) {
        setResolved(null)
        return
      }
      initFieldChecksForCandidate(item, 'missing')
      const cacheKey = buildScrapeCandidateKey(item, idx)
      const cached = resolveCacheRef.current[cacheKey]
      if (cached) {
        setResolved(cached)
        applyResolvedChecks(item, cached)
        return
      }
      setResolved(null)
      resolveMutation.mutate({ item, cacheKey, fetchCover: true })
    },
    [applyResolvedChecks, initFieldChecksForCandidate, resolveMutation],
  )

  // 后台并发预加载排名靠前（idx = 1..preloadCount）的候选详情，点选秒切
  useEffect(() => {
    if (!open || candidates.length <= 1 || preloadCount <= 1) return
    const epoch = searchEpochRef.current
    const limit = Math.min(preloadCount, candidates.length)
    for (let idx = 1; idx < limit; idx++) {
      const item = candidates[idx]
      if (!item) continue
      const key = buildScrapeCandidateKey(item, idx)
      if (resolveCacheRef.current[key] || preloadingKeysRef.current[key]) {
        continue
      }
      setPreloadingKeys((prev) => ({ ...prev, [key]: true }))
      const api = createApiClient()
      void api
        .POST('/api/plugins/scrape/resolve', {
          body: {
            plugin_id: item.plugin_id,
            external_id: item.external_id ?? null,
            title: item.title || queryTitle.trim() || current?.title || '',
            artist: item.artist ?? (queryArtist.trim() || null),
            album: item.album ?? (queryAlbum.trim() || null),
            duration_seconds:
              item.duration_seconds ?? current?.durationSeconds ?? null,
            cover_url: item.cover_url ?? null,
            fetch_cover: true,
            prefer_verbatim: true,
          },
        })
        .then((resp) => {
          const data = unwrapApiData(resp)
          if (searchEpochRef.current !== epoch) return
          setResolveCache((prev) => ({ ...prev, [key]: data }))
        })
        .catch(() => {
          // 后台预加载失败静默忽略，用户点选时会按需重试
        })
        .finally(() => {
          setPreloadingKeys((prev) => {
            if (!prev[key]) return prev
            const next = { ...prev }
            delete next[key]
            return next
          })
        })
    }
  }, [
    open,
    candidates,
    preloadCount,
    queryTitle,
    queryArtist,
    queryAlbum,
    current,
  ])

  const searchMutation = useMutation({
    mutationFn: async (params: {
      title: string
      artist: string
      album: string
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/search', {
        body: {
          title: params.title.trim(),
          artist: params.artist.trim() || null,
          album: params.album.trim() || null,
          duration_seconds: current?.durationSeconds ?? null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      searchEpochRef.current += 1
      setResolveCache({})
      setPreloadingKeys({})
      setCandidates(data.candidates ?? [])
      setSearchErrors(data.errors ?? [])
      if ((data.candidates?.length ?? 0) > 0) {
        selectCandidate(0, data.candidates)
      } else {
        setSelectedIdx(0)
        setResolved(null)
      }
    },
    onError: (err) => {
      onNotify(`聚合搜索失败：${getErrorMessage(err)}`)
    },
  })

  // 打开弹窗时自动初始化搜索词并触发一次聚合搜索
  const currentRef = useRef(current)
  currentRef.current = current
  const { mutate: triggerSearch } = searchMutation
  const currentSongId = current?.songId ?? null
  useEffect(() => {
    const snap = currentRef.current
    if (!open || !snap || currentSongId == null) return
    setQueryTitle(snap.title)
    setQueryArtist(snap.artist)
    setQueryAlbum(snap.album)
    setCandidates([])
    setSearchErrors([])
    setResolved(null)
    if (snap.title.trim()) {
      triggerSearch({
        title: snap.title,
        artist: snap.artist,
        album: snap.album,
      })
    }
  }, [open, currentSongId, triggerSearch])

  const selectedCandidate = candidates[selectedIdx] ?? null
  const primaryLyricsCand = resolved?.lyrics_candidates?.[0] ?? null
  const chosenLyrics = useMemo(
    () =>
      buildChosenLyricsPayload(
        primaryLyricsCand,
        selectedCandidate?.lyrics_lrc,
        includeTranslation,
      ),
    [primaryLyricsCand, selectedCandidate, includeTranslation],
  )

  const directSaveMutation = useMutation({
    mutationFn: async () => {
      if (!current || !selectedCandidate) {
        throw new Error('请先选择一条刮削候选')
      }
      const fields: ScrapeApplyFields = {}
      let hasAnyField = false
      for (const { key } of DIFF_FIELD_META) {
        if (!checkedFields[key]) continue
        const val = extractCandidateField(selectedCandidate, key)
        if (!val) continue
        hasAnyField = true
        if (key === 'year') {
          fields.year = Number(val)
        } else if (key === 'bpm') {
          fields.bpm = Number(val)
        } else {
          fields[key] = val
        }
      }
      const shouldSaveCover =
        applyCover &&
        Boolean(resolved?.cover_preview_data_url || selectedCandidate.cover_url)
      const shouldSaveLyrics = applyLyrics && Boolean(chosenLyrics?.text)
      if (!hasAnyField && !shouldSaveCover && !shouldSaveLyrics) {
        throw new Error('请至少勾选一项要应用的元数据、封面或歌词')
      }

      const api = createApiClient()
      const resp = await api.POST('/api/plugins/scrape/apply', {
        body: {
          song_id: current.songId,
          // 用户已在 Diff 面板显式勾选具体字段，按 overwrite 写入勾选字段
          mode: 'overwrite',
          fields,
          apply_cover: shouldSaveCover,
          cover_plugin_id: selectedCandidate.plugin_id,
          cover_url: selectedCandidate.cover_url ?? null,
          cover_data_url: resolved?.cover_preview_data_url ?? null,
          cover_mime: resolved?.cover_mime ?? null,
          apply_lyrics: shouldSaveLyrics,
          lyrics_text: shouldSaveLyrics ? (chosenLyrics?.text ?? null) : null,
          lyrics_format: shouldSaveLyrics
            ? (chosenLyrics?.format ?? 'lrc')
            : null,
          allow_overlay_fallback: true,
        },
      })
      return {
        res: unwrapApiData(resp),
        appliedMeta: {
          title: fields.title ?? undefined,
          artist: fields.artist ?? undefined,
          album: fields.album,
        },
      }
    },
    onSuccess: ({ res, appliedMeta }) => {
      teardownLivePreview()
      if (res.cover_saved && current) {
        bumpSongArtworkRevision(current.songId)
      }
      if (current) {
        if (
          appliedMeta.title !== undefined ||
          appliedMeta.artist !== undefined ||
          appliedMeta.album !== undefined
        ) {
          usePlayerStore
            .getState()
            .patchTrackMetadata(current.songId, appliedMeta)
        }
        void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
        void queryClient.invalidateQueries({
          queryKey: ['song-detail', current.songId],
        })
        void queryClient.invalidateQueries({
          queryKey: ['song-lyrics', current.songId],
        })
        void queryClient.invalidateQueries({
          queryKey: ['song-artwork-meta', current.songId],
        })
      }
      const fallbackHint = res.used_overlay_fallback
        ? '（只读曲库：已安全落盘本地覆盖层）'
        : ''
      onNotify(
        `✓ 刮削已保存（更新 ${res.applied_fields.length} 项）${fallbackHint}`,
      )
      onSavedDirectly()
      onClose()
    },
    onError: (err) => {
      onNotify(`保存刮削结果失败：${getErrorMessage(err)}`)
    },
  })

  const teardownLivePreview = useCallback(() => {
    const snap = previewSnapshotRef.current
    if (snap) {
      previewSnapshotRef.current = null
      usePlayerStore.getState().exitScrapePreviewPlayback(snap)
    }
    useScrapePreviewStore.getState().clearPreview()
    setIsLivePreviewing(false)
  }, [])

  const hasAnyCheckedToSave = useMemo(() => {
    const hasField = DIFF_FIELD_META.some(
      ({ key }) =>
        Boolean(checkedFields[key]) &&
        selectedCandidate != null &&
        Boolean(extractCandidateField(selectedCandidate, key)),
    )
    const hasCover =
      applyCover &&
      Boolean(resolved?.cover_preview_data_url || selectedCandidate?.cover_url)
    const hasLyrics = applyLyrics && Boolean(chosenLyrics?.text)
    return hasField || hasCover || hasLyrics
  }, [
    checkedFields,
    selectedCandidate,
    applyCover,
    resolved,
    applyLyrics,
    chosenLyrics,
  ])

  const livePreviewDraft = useMemo<ScrapePreviewDraft | null>(() => {
    if (!current || !selectedCandidate) return null
    const candTitle = extractCandidateField(selectedCandidate, 'title')
    const candArtist = extractCandidateField(selectedCandidate, 'artist')
    const candAlbum = extractCandidateField(selectedCandidate, 'album')
    // 若用户尚未勾选任何项（如原曲已有封面歌词导致默认仅选缺失项为空），实景预览仍展示完整候选效果方便直观判断
    const previewAllCandidate = !hasAnyCheckedToSave
    const title =
      (previewAllCandidate || checkedFields.title) && candTitle
        ? candTitle
        : current.title
    const artist =
      (previewAllCandidate || checkedFields.artist) && candArtist
        ? candArtist
        : current.artist
    const album =
      (previewAllCandidate || checkedFields.album) && candAlbum
        ? candAlbum
        : current.album || null
    const showCover =
      (previewAllCandidate || applyCover) &&
      Boolean(resolved?.cover_preview_data_url)
    const showLyrics =
      (previewAllCandidate || applyLyrics) && Boolean(chosenLyrics?.text)

    return {
      songId: current.songId,
      sourceLabel: selectedCandidate.plugin_name || selectedCandidate.plugin_id,
      candidateIndex: selectedIdx,
      totalCandidates: candidates.length,
      title,
      artist,
      album,
      coverDataUrl: showCover
        ? (resolved?.cover_preview_data_url ?? null)
        : null,
      applyCover: showCover,
      lyricsText: showLyrics ? (chosenLyrics?.text ?? null) : null,
      lyricsFormat: showLyrics ? (chosenLyrics?.format ?? 'lrc') : null,
      applyLyrics: showLyrics,
      canSave: hasAnyCheckedToSave,
      busy: resolveMutation.isPending || directSaveMutation.isPending,
    }
  }, [
    current,
    selectedCandidate,
    hasAnyCheckedToSave,
    checkedFields,
    applyCover,
    applyLyrics,
    resolved,
    chosenLyrics,
    selectedIdx,
    candidates.length,
    resolveMutation.isPending,
    directSaveMutation.isPending,
  ])

  const livePreviewHandlersRef = useRef({
    step: (_delta: -1 | 1) => {},
    returnToModal: () => {},
    save: () => {},
    exit: () => {},
  })
  livePreviewHandlersRef.current = {
    step: (delta) => {
      if (candidates.length <= 1) return
      const nextIdx =
        (selectedIdx + delta + candidates.length) % candidates.length
      selectCandidate(nextIdx, candidates)
    },
    returnToModal: () => {
      teardownLivePreview()
    },
    save: () => {
      if (!hasAnyCheckedToSave) {
        onNotify('当前未勾选需要写入的项，已返回弹窗请勾选后保存')
        teardownLivePreview()
        return
      }
      directSaveMutation.mutate()
    },
    exit: () => {
      teardownLivePreview()
    },
  }

  useEffect(() => {
    if (!isLivePreviewing || !livePreviewDraft) return
    useScrapePreviewStore.getState().updateDraft(livePreviewDraft)
  }, [isLivePreviewing, livePreviewDraft])

  useEffect(() => {
    if (!open && isLivePreviewing) {
      teardownLivePreview()
    }
  }, [open, isLivePreviewing, teardownLivePreview])

  useEffect(() => {
    return () => {
      const snap = previewSnapshotRef.current
      if (snap) {
        previewSnapshotRef.current = null
        usePlayerStore.getState().exitScrapePreviewPlayback(snap)
        useScrapePreviewStore.getState().clearPreview()
      }
    }
  }, [])

  const handleStartLivePreview = useCallback(() => {
    if (!current || !selectedCandidate || !livePreviewDraft) return
    setCoverLightboxFocus(null)
    const snapshot = usePlayerStore.getState().enterScrapePreviewPlayback({
      id: current.songId,
      title: current.title,
      artist: current.artist,
      album: current.album || null,
      durationSeconds: current.durationSeconds ?? null,
    })
    previewSnapshotRef.current = snapshot
    useScrapePreviewStore.getState().startPreview({
      draft: livePreviewDraft,
      playbackSnapshot: snapshot,
      handlers: {
        onStepCandidate: (delta) => livePreviewHandlersRef.current.step(delta),
        onReturnToModal: () => livePreviewHandlersRef.current.returnToModal(),
        onSaveFromPreview: () => livePreviewHandlersRef.current.save(),
        onExitPreview: () => livePreviewHandlersRef.current.exit(),
      },
    })
    setIsLivePreviewing(true)
  }, [current, selectedCandidate, livePreviewDraft])

  const handleFillForm = () => {
    if (!selectedCandidate || !onFillForm) return
    const fill: TrackScrapeFormFill = {}
    for (const { key } of DIFF_FIELD_META) {
      if (!checkedFields[key]) continue
      const val = extractCandidateField(selectedCandidate, key)
      if (val) fill[key] = val
    }
    if (applyCover && resolved?.cover_preview_data_url) {
      fill.coverDataUrl = resolved.cover_preview_data_url
    }
    if (applyLyrics && chosenLyrics) {
      fill.lyricsText = chosenLyrics.text
      fill.lyricsFormat = chosenLyrics.format
    }
    onFillForm(fill)
    onNotify('✓ 已将勾选的刮削内容填入编辑表单，可继续微调后保存')
    onClose()
  }

  return (
    <>
      <ModalShell
        open={open && !isLivePreviewing}
        onClose={onClose}
        ariaLabel="在线聚合刮削元数据与歌词"
        backdropAriaLabel="关闭在线刮削弹窗"
        zIndexClassName="z-[65]"
        panelClassName="flex max-h-[88vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
        panelStyle={{ background: 'var(--bg-canvas)' }}
      >
        {/* Header */}
        <div
          className="flex shrink-0 items-center justify-between border-b px-4 py-3"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center gap-2 font-semibold">
            <Sparkles
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>一站式在线聚合刮削</span>
            {current && (
              <span
                className="truncate text-xs font-normal"
                style={{ color: 'var(--text-secondary)' }}
              >
                · {current.title}
              </span>
            )}
          </div>
          <div className="flex items-center gap-2">
            {current && (
              <button
                type="button"
                onClick={async () => {
                  try {
                    const api = createApiClient()
                    const resp = await api.POST(
                      '/api/scrape/songs/{id}/state',
                      {
                        params: { path: { id: current.songId } },
                        body: { action: 'mark_instrumental' },
                      },
                    )
                    unwrapApiData(resp)
                    void queryClient.invalidateQueries({
                      queryKey: ['scrape-reviews'],
                    })
                    onNotify('✓ 已标记为纯音乐，后续自动刮削将跳过歌词补全')
                  } catch (err) {
                    onNotify(
                      `标记纯音乐失败：${err instanceof Error ? err.message : String(err)}`,
                    )
                  }
                }}
                title="标记为纯音乐/伴奏，后续自动刮削不再反复匹配人声歌词"
                className="h-7 rounded-md border px-2 text-[11px] hover:bg-[var(--bg-hover)]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                标记纯音乐
              </button>
            )}
            <label className="inline-flex items-center gap-1.5 text-[11px]">
              <span style={{ color: 'var(--text-secondary)' }}>详情预加载</span>
              <select
                aria-label="刮削详情预加载条数"
                value={preloadCount}
                onChange={(e) => {
                  const next = Number(e.target.value)
                  setPreloadCount(next)
                  saveScrapePreloadCount(next)
                }}
                className="h-7 rounded-md border px-2 text-[11px]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                {SCRAPE_PRELOAD_OPTIONS.map((opt) => (
                  <option key={opt.value} value={opt.value}>
                    {opt.label}
                  </option>
                ))}
              </select>
            </label>
            <button
              type="button"
              onClick={onClose}
              aria-label="关闭刮削工作台"
              className="rounded p-1 hover:bg-[var(--bg-hover)]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        {/* Editable Query Bar */}
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (queryTitle.trim()) {
              searchMutation.mutate({
                title: queryTitle,
                artist: queryArtist,
                album: queryAlbum,
              })
            }
          }}
          className="flex shrink-0 flex-wrap items-center gap-2 border-b px-4 py-2.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <input
            value={queryTitle}
            onChange={(e) => setQueryTitle(e.target.value)}
            placeholder="歌曲标题"
            aria-label="刮削搜索标题"
            className="h-8 min-w-[160px] flex-1 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <input
            value={queryArtist}
            onChange={(e) => setQueryArtist(e.target.value)}
            placeholder="艺人（可选）"
            aria-label="刮削搜索艺人"
            className="h-8 w-40 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <input
            value={queryAlbum}
            onChange={(e) => setQueryAlbum(e.target.value)}
            placeholder="专辑（可选）"
            aria-label="刮削搜索专辑"
            className="h-8 w-40 rounded-md border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <button
            type="submit"
            disabled={searchMutation.isPending || !queryTitle.trim()}
            className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-50"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            {searchMutation.isPending ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : (
              <Search className="h-3.5 w-3.5" />
            )}
            聚合搜索
          </button>
        </form>

        {/* Main Split Body */}
        <div className="grid min-h-0 flex-1 grid-cols-1 divide-y overflow-hidden md:grid-cols-12 md:divide-x md:divide-y-0">
          {/* Left: Candidate List */}
          <div
            className="flex min-h-0 flex-col overflow-y-auto p-3 md:col-span-5"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            <div className="mb-2 flex items-center justify-between text-[11px]">
              <span style={{ color: 'var(--text-secondary)' }}>
                多源候选结果 ({candidates.length})
              </span>
              {searchErrors.length > 0 && (
                <span
                  className="inline-flex items-center gap-1 text-[10.5px]"
                  style={{ color: '#d97706' }}
                  title={searchErrors
                    .map((e) => `${e.plugin_id}: ${e.message}`)
                    .join('\n')}
                >
                  <AlertTriangle className="h-3 w-3" />
                  {searchErrors.length} 源超时/报错
                </span>
              )}
            </div>

            {searchMutation.isPending ? (
              <div
                className="flex flex-1 items-center justify-center gap-2 py-12 text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                <Loader2 className="h-4 w-4 animate-spin" />
                正在并发查询已启用的元数据插件…
              </div>
            ) : candidates.length === 0 ? (
              <div
                className="flex flex-1 flex-col items-center justify-center gap-2 py-12 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                <Music2 className="h-6 w-6 opacity-50" />
                <span>
                  暂无匹配候选，请调整关键词或在「插件」页启用元数据源
                </span>
              </div>
            ) : (
              <div className="space-y-1.5">
                {candidates.map((item, idx) => {
                  const active = idx === selectedIdx
                  const scorePct = Math.round((item.match_score ?? 0) * 100)
                  const cacheKey = buildScrapeCandidateKey(item, idx)
                  const cached = resolveCache[cacheKey]
                  const isPreloading = Boolean(preloadingKeys[cacheKey])
                  const lyrBadge = formatLyricsBadge(
                    cached?.lyrics_candidates?.[0],
                  )
                  return (
                    <button
                      key={cacheKey}
                      type="button"
                      onClick={() => selectCandidate(idx, candidates)}
                      className="flex w-full items-center gap-2.5 rounded-lg border p-2 text-left transition"
                      style={{
                        background: active
                          ? 'var(--accent-soft)'
                          : 'var(--bg-surface)',
                        borderColor: active
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                      }}
                    >
                      <div
                        className="flex h-10 w-10 shrink-0 items-center justify-center overflow-hidden rounded-md border"
                        style={{
                          background: 'var(--bg-elevated)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        {cached?.cover_preview_data_url ? (
                          <img
                            src={cached.cover_preview_data_url}
                            alt=""
                            className="h-full w-full object-cover"
                          />
                        ) : isPreloading ? (
                          <Loader2
                            className="h-3.5 w-3.5 animate-spin"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        ) : (
                          <ImageIcon
                            className="h-4 w-4 opacity-40"
                            style={{ color: 'var(--text-muted)' }}
                          />
                        )}
                      </div>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-2">
                          <span className="truncate text-xs font-semibold">
                            {item.title || '未命名曲目'}
                          </span>
                          <span
                            className="font-mono-num shrink-0 rounded px-1.5 py-0.5 text-[10px] font-medium"
                            style={{
                              background: 'var(--bg-elevated)',
                              color:
                                scorePct >= 85
                                  ? '#10b981'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            {scorePct}%
                          </span>
                        </div>
                        <div
                          className="mt-0.5 truncate text-[11px]"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {item.artist || '未知艺人'}
                          {item.album ? ` · ${item.album}` : ''}
                        </div>
                        <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[10.5px]">
                          <span
                            className="rounded px-1.5 py-0.5 font-medium"
                            style={{
                              background: 'var(--bg-elevated)',
                              color: 'var(--accent-primary)',
                            }}
                          >
                            {item.plugin_name}
                          </span>
                          {lyrBadge && (
                            <span
                              className="font-mono-num rounded px-1.5 py-0.5 text-[10px]"
                              style={{
                                background: lyrBadge.isVerbatim
                                  ? 'rgba(16, 185, 129, 0.14)'
                                  : 'var(--bg-elevated)',
                                color: lyrBadge.isVerbatim
                                  ? '#10b981'
                                  : 'var(--text-secondary)',
                              }}
                            >
                              {lyrBadge.label}
                            </span>
                          )}
                          {item.year ? (
                            <span
                              className="font-mono-num"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {item.year}
                            </span>
                          ) : null}
                          {item.duration_seconds ? (
                            <span
                              className="font-mono-num"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {formatDuration(item.duration_seconds)}
                            </span>
                          ) : null}
                        </div>
                      </div>
                    </button>
                  )
                })}
              </div>
            )}
          </div>

          {/* Right: Field Diff + Cover Compare + Verbatim Lyrics Preview */}
          <div
            className="flex min-h-0 flex-col gap-4 overflow-y-auto p-4 md:col-span-7"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            {!selectedCandidate ? (
              <div
                className="flex flex-1 items-center justify-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                请先从左侧列表选择一条候选进行 Diff 对比与歌词预览
              </div>
            ) : (
              <>
                {/* Cover Comparison */}
                <div
                  className="rounded-lg border p-3"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5 text-xs font-medium">
                      <ImageIcon className="h-3.5 w-3.5" />
                      <span>高清封面对比</span>
                      {currentCoverDim && (
                        <span
                          className="font-mono-num rounded px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            background: 'var(--bg-elevated)',
                            color: 'var(--text-muted)',
                          }}
                        >
                          当前 {currentCoverDim.width}×{currentCoverDim.height}
                        </span>
                      )}
                      {resolved?.cover_width && resolved?.cover_height && (
                        <span
                          className="font-mono-num rounded px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            background: 'var(--accent-soft)',
                            color: 'var(--accent-primary)',
                          }}
                        >
                          候选 {resolved.cover_width}×{resolved.cover_height}
                        </span>
                      )}
                    </div>
                    <div className="flex items-center gap-3">
                      {((currentCoverFullUrl && !currentCoverFailed) ||
                        resolved?.cover_preview_data_url) && (
                        <button
                          type="button"
                          onClick={() => setCoverLightboxFocus('compare')}
                          className="inline-flex items-center gap-1 text-[11px] font-medium hover:underline"
                          style={{ color: 'var(--accent-primary)' }}
                        >
                          <Maximize2 className="h-3 w-3" />
                          <span>大图对比</span>
                        </button>
                      )}
                      <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs">
                        <input
                          type="checkbox"
                          checked={applyCover}
                          disabled={
                            !resolved?.cover_preview_data_url &&
                            !selectedCandidate.cover_url
                          }
                          onChange={(e) => setApplyCover(e.target.checked)}
                          className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
                        />
                        <span>应用候选封面</span>
                      </label>
                    </div>
                  </div>
                  <div className="flex items-center gap-4">
                    <div className="flex flex-col items-center gap-1">
                      <button
                        type="button"
                        disabled={!currentCoverFullUrl || currentCoverFailed}
                        onClick={() => setCoverLightboxFocus('current')}
                        title={
                          currentCoverFullUrl && !currentCoverFailed
                            ? '点击放大查看当前封面'
                            : '当前无封面'
                        }
                        className="group relative flex h-24 w-24 items-center justify-center overflow-hidden rounded-lg border transition enabled:cursor-zoom-in enabled:hover:border-[var(--accent-primary)]"
                        style={{
                          background: 'var(--bg-elevated)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        {currentCoverFullUrl && !currentCoverFailed ? (
                          <img
                            src={currentCoverFullUrl}
                            alt="当前封面"
                            className="h-full w-full object-cover"
                            onLoad={(e) => {
                              const { naturalWidth, naturalHeight } =
                                e.currentTarget
                              if (naturalWidth > 0 && naturalHeight > 0) {
                                setCurrentCoverDim({
                                  width: naturalWidth,
                                  height: naturalHeight,
                                })
                              }
                            }}
                            onError={() => {
                              setCurrentCoverFailed(true)
                              setCurrentCoverDim(null)
                            }}
                          />
                        ) : (
                          <span
                            className="text-[10px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            无封面
                          </span>
                        )}
                      </button>
                      <span
                        className="text-[10.5px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        当前封面
                      </span>
                    </div>

                    <span
                      className="text-xs"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      →
                    </span>

                    <div className="flex flex-col items-center gap-1">
                      <button
                        type="button"
                        disabled={!resolved?.cover_preview_data_url}
                        onClick={() => setCoverLightboxFocus('candidate')}
                        title={
                          resolved?.cover_preview_data_url
                            ? '点击放大查看候选封面'
                            : '暂无候选封面'
                        }
                        className="group relative flex h-24 w-24 items-center justify-center overflow-hidden rounded-lg border transition enabled:cursor-zoom-in enabled:hover:border-[var(--accent-primary)]"
                        style={{
                          background: 'var(--bg-elevated)',
                          borderColor: 'var(--border-subtle)',
                        }}
                      >
                        {resolveMutation.isPending ? (
                          <Loader2 className="h-4 w-4 animate-spin opacity-60" />
                        ) : resolved?.cover_preview_data_url ? (
                          <img
                            src={resolved.cover_preview_data_url}
                            alt="候选高清封面"
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <span
                            className="text-[10px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            无封面
                          </span>
                        )}
                      </button>
                      <span
                        className="text-[10.5px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        候选封面
                      </span>
                    </div>
                  </div>
                </div>

                {/* Field-by-field Diff */}
                <div
                  className="rounded-lg border p-3"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="mb-2 flex items-center justify-between gap-2">
                    <span className="text-xs font-medium">
                      元数据字段逐项对比
                    </span>
                    <div className="flex items-center gap-2 text-[11px]">
                      <button
                        type="button"
                        onClick={() =>
                          initFieldChecksForCandidate(
                            selectedCandidate,
                            'missing',
                          )
                        }
                        className="hover:underline"
                        style={{ color: 'var(--accent-primary)' }}
                      >
                        仅选缺失项
                      </button>
                      <button
                        type="button"
                        onClick={() =>
                          initFieldChecksForCandidate(selectedCandidate, 'all')
                        }
                        className="hover:underline"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        全选差异项
                      </button>
                    </div>
                  </div>

                  <div className="space-y-1.5">
                    {DIFF_FIELD_META.map(({ key, label }) => {
                      const candVal = extractCandidateField(
                        selectedCandidate,
                        key,
                      )
                      if (!candVal) return null
                      const curVal = current?.[key]?.trim() ?? ''
                      const same = curVal === candVal
                      return (
                        <label
                          key={key}
                          className="flex cursor-pointer items-center gap-2 rounded border px-2.5 py-1.5 text-xs"
                          style={{
                            background: 'var(--bg-elevated)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        >
                          <input
                            type="checkbox"
                            checked={Boolean(checkedFields[key])}
                            onChange={(e) =>
                              setCheckedFields((prev) => ({
                                ...prev,
                                [key]: e.target.checked,
                              }))
                            }
                            className="h-3.5 w-3.5 shrink-0 accent-[var(--accent-primary)]"
                          />
                          <span
                            className="w-12 shrink-0 text-[11px] font-medium"
                            style={{ color: 'var(--text-secondary)' }}
                          >
                            {label}
                          </span>
                          <span
                            className="min-w-0 flex-1 truncate text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                            title={curVal || '（空）'}
                          >
                            {curVal || '（空）'}
                          </span>
                          <span style={{ color: 'var(--text-muted)' }}>→</span>
                          <span
                            className="min-w-0 flex-1 truncate font-medium"
                            style={{
                              color: same
                                ? 'var(--text-secondary)'
                                : 'var(--text-primary)',
                            }}
                            title={candVal}
                          >
                            {candVal}
                          </span>
                        </label>
                      )
                    })}
                  </div>
                </div>

                {/* Lyrics Preview & Source Switcher */}
                <div
                  className="rounded-lg border p-3"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5 text-xs font-medium">
                      <span>歌词预览</span>
                      {chosenLyrics && (
                        <span
                          className="rounded px-1.5 py-0.5 text-[10.5px]"
                          style={{
                            background: 'var(--accent-soft)',
                            color: 'var(--accent-primary)',
                          }}
                        >
                          {chosenLyrics.badge}
                        </span>
                      )}
                      {resolved?.selected_lyrics_plugin_id && (
                        <span
                          className="text-[11px] font-normal"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          来源：{resolved.selected_lyrics_plugin_id}
                        </span>
                      )}
                    </div>

                    <div className="flex flex-wrap items-center gap-2">
                      {enabledLyricsPlugins.length > 0 && (
                        <select
                          aria-label="切换歌词源"
                          value={lyricsOverridePlugin}
                          onChange={(e) => {
                            const nextId = e.target.value
                            setLyricsOverridePlugin(nextId)
                            resolveMutation.mutate({
                              item: selectedCandidate,
                              lyricsPluginId: nextId || undefined,
                              fetchCover: false,
                            })
                          }}
                          className="h-7 rounded border px-1.5 text-[11px]"
                          style={{
                            background: 'var(--bg-elevated)',
                            borderColor: 'var(--border-subtle)',
                            color: 'var(--text-primary)',
                          }}
                        >
                          <option value="">自动匹配歌词源</option>
                          {enabledLyricsPlugins.map((p) => (
                            <option key={p.id} value={p.id}>
                              换歌词源：{p.name}
                            </option>
                          ))}
                        </select>
                      )}
                      {primaryLyricsCand?.translated_lyrics?.trim() && (
                        <label className="inline-flex cursor-pointer items-center gap-1 text-[11px]">
                          <input
                            type="checkbox"
                            checked={includeTranslation}
                            onChange={(e) =>
                              setIncludeTranslation(e.target.checked)
                            }
                            className="h-3 w-3 accent-[var(--accent-primary)]"
                          />
                          <span>含译文</span>
                        </label>
                      )}
                      <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs">
                        <input
                          type="checkbox"
                          checked={applyLyrics}
                          disabled={!chosenLyrics}
                          onChange={(e) => setApplyLyrics(e.target.checked)}
                          className="h-3.5 w-3.5 accent-[var(--accent-primary)]"
                        />
                        <span>应用歌词</span>
                      </label>
                    </div>
                  </div>

                  <ReadableLyricsPreview
                    lyricsText={chosenLyrics?.text ?? null}
                    currentLyrics={current?.lyrics ?? null}
                    loading={resolveMutation.isPending}
                    durationSeconds={current?.durationSeconds ?? null}
                    isCurrentPlayingTrack={isScrapingCurrentPlayingTrack}
                    positionSeconds={livePositionSeconds}
                    onSeekTo={
                      isScrapingCurrentPlayingTrack ? seekTo : undefined
                    }
                  />
                </div>
              </>
            )}
          </div>
        </div>

        {/* Footer Actions */}
        <div
          className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-t px-4 py-3"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            遵循曲库只读保护与 Overlay / Sidecar / Embedded 保存策略
          </span>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={!selectedCandidate || !current}
              onClick={handleStartLivePreview}
              title="在真实沉浸播放页试看封面取色、标题排版与逐字歌词对轴（单曲循环，不修改当前播放列表）"
              className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
              style={{
                background: 'var(--accent-soft)',
                borderColor: 'var(--accent-primary)',
                color: 'var(--accent-primary)',
              }}
            >
              <Eye className="h-3.5 w-3.5" />
              <span>播放页实景预览</span>
            </button>
            {onFillForm ? (
              <button
                type="button"
                disabled={!selectedCandidate}
                onClick={handleFillForm}
                className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Check className="h-3.5 w-3.5" />
                填入编辑表单
              </button>
            ) : onOpenTagEditor ? (
              <button
                type="button"
                onClick={() => {
                  onClose()
                  onOpenTagEditor()
                }}
                className="inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Tag className="h-3.5 w-3.5" />
                完整编辑标签
              </button>
            ) : null}
            <button
              type="button"
              disabled={!selectedCandidate || directSaveMutation.isPending}
              onClick={() => directSaveMutation.mutate()}
              className="inline-flex h-8 items-center gap-1.5 rounded-md px-3.5 text-xs font-medium disabled:opacity-45"
              style={{
                background: 'var(--accent-primary)',
                color: '#fff',
              }}
            >
              <Save className="h-3.5 w-3.5" />
              {directSaveMutation.isPending ? '保存中…' : '直接安全保存'}
            </button>
          </div>
        </div>
      </ModalShell>

      <CoverLightboxModal
        open={open && !isLivePreviewing && coverLightboxFocus != null}
        initialFocus={coverLightboxFocus ?? 'compare'}
        currentCoverUrl={
          currentCoverFullUrl && !currentCoverFailed
            ? currentCoverFullUrl
            : null
        }
        currentDimensions={currentCoverDim}
        candidateCoverUrl={resolved?.cover_preview_data_url ?? null}
        candidateDimensions={
          resolved?.cover_width && resolved?.cover_height
            ? { width: resolved.cover_width, height: resolved.cover_height }
            : null
        }
        candidateSourceLabel={
          selectedCandidate
            ? selectedCandidate.plugin_name || selectedCandidate.plugin_id
            : null
        }
        onClose={() => setCoverLightboxFocus(null)}
      />
    </>
  )
}

interface DirectTrackScrapeModalProps {
  target: TagEditTarget | null
  onClose: () => void
  onOpenTagEditor?: (target: TagEditTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 播放页直达单曲在线刮削弹窗：
 * 无需先展开「编辑歌曲信息」抽屉，直接基于目标曲目触发聚合搜歌并在后台补拉完整字段供 Diff 对比与一键落盘。
 */
export function DirectTrackScrapeModal({
  target,
  onClose,
  onOpenTagEditor,
  onNotify,
}: DirectTrackScrapeModalProps) {
  const songId = target?.id ?? null

  const { data: detail } = useQuery({
    queryKey: ['song-detail', songId],
    enabled: songId != null,
    queryFn: async () => {
      if (songId == null) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}', {
        params: { path: { id: songId } },
      })
      return unwrapApiData(resp)
    },
  })

  const { data: lyricsData } = useQuery({
    queryKey: ['song-lyrics', songId],
    enabled: songId != null,
    queryFn: async () => {
      if (songId == null) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}/lyrics', {
        params: { path: { id: songId } },
      })
      return unwrapApiData(resp)
    },
  })

  const { data: artworkMeta } = useQuery({
    queryKey: ['song-artwork-meta', songId],
    enabled: songId != null,
    queryFn: async () => {
      if (songId == null) return null
      const api = createApiClient()
      const resp = await api.GET(
        '/api/library/artwork/{owner_kind}/{owner_id}',
        {
          params: { path: { owner_kind: 'song', owner_id: songId } },
        },
      )
      if (!resp.response.ok) return null
      return unwrapApiData(resp)
    },
  })

  const currentValues = useMemo<TrackScrapeCurrentValues | null>(() => {
    if (!target) return null
    return {
      songId: target.id,
      title: detail?.title ?? target.title ?? '',
      artist: detail?.artist ?? target.artist ?? '',
      album: detail?.album ?? target.album ?? '',
      genre: detail?.genre ?? '',
      year: detail?.year ? String(detail.year) : '',
      bpm: detail?.bpm ? String(detail.bpm) : '',
      language: detail?.language ?? '',
      grouping: detail?.grouping ?? '',
      composer: detail?.composer ?? '',
      lyricist: detail?.lyricist ?? '',
      arranger: detail?.arranger ?? '',
      comment: detail?.comment ?? '',
      lyrics: lyricsData?.raw ?? lyricsData?.lyrics ?? lyricsData?.plain ?? '',
      durationSeconds: detail?.duration_seconds ?? null,
      hasCover: artworkMeta != null && artworkMeta.source_kind !== 'none',
    }
  }, [target, detail, lyricsData, artworkMeta])

  return (
    <TrackScrapeModal
      open={target != null}
      current={currentValues}
      onClose={onClose}
      onOpenTagEditor={
        target && onOpenTagEditor ? () => onOpenTagEditor(target) : undefined
      }
      onSavedDirectly={() => {
        // TrackScrapeModal 内部已完成封面版本递增、玩家元数据同步与查询缓存失效
      }}
      onNotify={onNotify}
    />
  )
}
