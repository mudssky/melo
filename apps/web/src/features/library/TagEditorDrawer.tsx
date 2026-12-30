import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { HardDrive, Lock, Save, Sparkles, X } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  bumpSongArtworkRevision,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import { DrawerShell } from '../../components/MotionPrimitives'
import { getErrorMessage, readImageFileAsDataUrl } from '../../lib/format'
import { TagArtworkAndLyricsSection } from './TagArtworkAndLyricsSection'
import { TagBasicAndExtendedForm } from './TagBasicAndExtendedForm'
import { TagCustomFieldsSection } from './TagCustomFieldsSection'
import { type TrackScrapeFormFill, TrackScrapeModal } from './TrackScrapeModal'
import {
  type AssetSaveTarget,
  type CustomFieldDraft,
  type MetadataSaveStrategy,
  normalizeSongTagDraft,
  resolveEffectiveAssetDestination,
  resolveEffectiveMetadataDestination,
  type SaveCoverScope,
  type TagDictItem,
  type TagEditTarget,
} from './tagEditorPolicy'

export {
  formatArtworkSourceLabel,
  formatLyricsSourceLabel,
  formatMetadataSourceLabel,
  resolveEffectiveAssetDestination,
  resolveEffectiveMetadataDestination,
  type TagEditTarget,
} from './tagEditorPolicy'

interface TagEditorDrawerProps {
  target: TagEditTarget | null
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 右侧顶层滑出「编辑歌曲信息」抽屉：
 * - 清晰分区「基础元数据（标题/艺人/专辑/流派）」与「封面与歌词」；
 * - 标明三类信息当前来源（外置 Sidecar / 音频内嵌 / 本地覆盖层）；
 * - 默认加载设置页持久化保存策略，允许抽屉内按需单次独立覆盖。
 *
 * # 参数
 * - `target`：正在编辑的歌曲上下文（`null` 时关闭）
 * - `onClose`：关闭回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function TagEditorDrawer({
  target,
  onClose,
  onNotify,
}: TagEditorDrawerProps) {
  const queryClient = useQueryClient()
  const songId = target?.id ?? null

  const [title, setTitle] = useState('')
  const [artist, setArtist] = useState('')
  const [album, setAlbum] = useState('')
  const [genre, setGenre] = useState('')
  const [lyrics, setLyrics] = useState('')

  // 扩展标准音乐规范字段（year / bpm / language / grouping / composer / lyricist / arranger / comment）
  const [yearText, setYearText] = useState('')
  const [bpmText, setBpmText] = useState('')
  const [language, setLanguage] = useState('')
  const [grouping, setGrouping] = useState('')
  const [composer, setComposer] = useState('')
  const [lyricist, setLyricist] = useState('')
  const [arranger, setArranger] = useState('')
  const [comment, setComment] = useState('')
  const [showExtendedFields, setShowExtendedFields] = useState(false)

  // 可搜索复用的自定义标签与自定义 KV 灵活字段
  const customFieldSeqRef = useRef(1)
  const [songTags, setSongTags] = useState<string[]>([])
  const [initialSongTags, setInitialSongTags] = useState<string[]>([])
  const [tagDraft, setTagDraft] = useState('')
  const [customFields, setCustomFields] = useState<CustomFieldDraft[]>([])
  const [initialCustomFieldsJson, setInitialCustomFieldsJson] = useState('[]')
  const [newFieldKey, setNewFieldKey] = useState('')
  const [newFieldValue, setNewFieldValue] = useState('')

  const [initialTitle, setInitialTitle] = useState('')
  const [initialArtist, setInitialArtist] = useState('')
  const [initialAlbum, setInitialAlbum] = useState('')
  const [initialGenre, setInitialGenre] = useState('')
  const [initialLyrics, setInitialLyrics] = useState('')
  const [initialExtendedJson, setInitialExtendedJson] = useState('{}')

  const [metadataStrategy, setMetadataStrategy] =
    useState<MetadataSaveStrategy>('overlay')
  const [coverTarget, setCoverTarget] = useState<AssetSaveTarget>('sidecar')
  const [lyricsTarget, setLyricsTarget] = useState<AssetSaveTarget>('sidecar')
  const [userOverrodePolicy, setUserOverrodePolicy] = useState(false)

  const [lyricsFormat, setLyricsFormat] = useState('auto')
  const [coverScope, setCoverScope] = useState<SaveCoverScope>('track')
  const [coverDataUrl, setCoverDataUrl] = useState<string | null>(null)
  const [coverFileName, setCoverFileName] = useState<string | null>(null)
  const [coverLoadFailed, setCoverLoadFailed] = useState(false)
  const [scrapeModalOpen, setScrapeModalOpen] = useState(false)

  const { data: policy } = useQuery({
    queryKey: ['library-edit-policy'],
    enabled: target != null,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/edit-policy')
      return unwrapApiData(resp)
    },
  })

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

  const { data: lyricsMeta } = useQuery({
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

  const { data: tagDict = [] } = useQuery<TagDictItem[]>({
    queryKey: ['library', 'tags'],
    enabled: target != null,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/tags')
      const data = unwrapApiData(resp) as { items?: TagDictItem[] } | undefined
      return data?.items ?? []
    },
    staleTime: 15_000,
  })

  useEffect(() => {
    if (!target) return
    const t = target.title ?? ''
    const a = target.artist ?? ''
    const al = target.album ?? ''
    setTitle(t)
    setInitialTitle(t)
    setArtist(a)
    setInitialArtist(a)
    setAlbum(al)
    setInitialAlbum(al)
    setGenre('')
    setInitialGenre('')
    setLyrics('')
    setInitialLyrics('')
    setYearText('')
    setBpmText('')
    setLanguage('')
    setGrouping('')
    setComposer('')
    setLyricist('')
    setArranger('')
    setComment('')
    setInitialExtendedJson(
      JSON.stringify({
        yearText: '',
        bpmText: '',
        language: '',
        grouping: '',
        composer: '',
        lyricist: '',
        arranger: '',
        comment: '',
      }),
    )
    setSongTags([])
    setInitialSongTags([])
    setTagDraft('')
    setCustomFields([])
    setInitialCustomFieldsJson('[]')
    setNewFieldKey('')
    setNewFieldValue('')
    setUserOverrodePolicy(false)
    setLyricsFormat('auto')
    setCoverScope('track')
    setCoverDataUrl(null)
    setCoverFileName(null)
    setCoverLoadFailed(false)
  }, [target])

  useEffect(() => {
    if (!policy || userOverrodePolicy) return
    setMetadataStrategy(policy.metadata_save_strategy)
    setCoverTarget(policy.cover_save_strategy)
    setLyricsTarget(policy.lyrics_save_strategy)
  }, [policy, userOverrodePolicy])

  useEffect(() => {
    if (!detail) return
    const nextTitle = detail.title
    const nextArtist = detail.artist ?? ''
    const nextAlbum = detail.album ?? ''
    const nextGenre = detail.genre ?? ''
    const rawLyrics = detail.lyrics ?? ''
    const nextYear =
      detail.year != null && detail.year > 0 ? String(detail.year) : ''
    const nextBpm =
      detail.bpm != null && detail.bpm > 0 ? String(detail.bpm) : ''
    const nextLang = detail.language ?? ''
    const nextGrouping = detail.grouping ?? ''
    const nextComposer = detail.composer ?? ''
    const nextLyricist = detail.lyricist ?? ''
    const nextArranger = detail.arranger ?? ''
    const nextComment = detail.comment ?? ''
    const nextTags = (detail.tags ?? []).map((t) => t.name)
    const nextCustom = (detail.custom_fields ?? []).map((f) => ({
      id: customFieldSeqRef.current++,
      key: f.key,
      value: f.value,
    }))
    const nextCustomSnapshot = nextCustom.map(({ key, value }) => ({
      key,
      value,
    }))

    setTitle(nextTitle)
    setInitialTitle(nextTitle)
    setArtist(nextArtist)
    setInitialArtist(nextArtist)
    setAlbum(nextAlbum)
    setInitialAlbum(nextAlbum)
    setGenre(nextGenre)
    setInitialGenre(nextGenre)
    setLyrics(rawLyrics)
    setInitialLyrics(rawLyrics)
    setYearText(nextYear)
    setBpmText(nextBpm)
    setLanguage(nextLang)
    setGrouping(nextGrouping)
    setComposer(nextComposer)
    setLyricist(nextLyricist)
    setArranger(nextArranger)
    setComment(nextComment)
    setInitialExtendedJson(
      JSON.stringify({
        yearText: nextYear,
        bpmText: nextBpm,
        language: nextLang,
        grouping: nextGrouping,
        composer: nextComposer,
        lyricist: nextLyricist,
        arranger: nextArranger,
        comment: nextComment,
      }),
    )
    setSongTags(nextTags)
    setInitialSongTags(nextTags)
    setCustomFields(nextCustom)
    setInitialCustomFieldsJson(JSON.stringify(nextCustomSnapshot))
  }, [detail])

  const handleCoverPick = (file: File | undefined) => {
    if (!file) return
    void readImageFileAsDataUrl(file)
      .then((dataUrl) => {
        setCoverDataUrl(dataUrl)
        setCoverFileName(file.name)
        setCoverLoadFailed(false)
      })
      .catch((err) => onNotify(getErrorMessage(err)))
  }

  const readOnly = detail?.read_only ?? false
  const coverSourceKind = artworkMeta?.source_kind ?? null
  const lyricsSourceKind =
    lyricsMeta?.lyrics_source_kind ?? detail?.lyrics_source_kind ?? null

  const coverDest = resolveEffectiveAssetDestination(
    coverTarget,
    coverSourceKind,
    readOnly,
  )
  const lyricsDest = resolveEffectiveAssetDestination(
    lyricsTarget,
    lyricsSourceKind,
    readOnly,
  )
  const metadataDestHint = resolveEffectiveMetadataDestination(
    metadataStrategy,
    readOnly,
  )

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (songId == null) throw new Error('未选择曲目')
      const api = createApiClient()

      const titleChanged = title.trim() !== initialTitle.trim()
      const artistChanged = artist.trim() !== initialArtist.trim()
      const albumChanged = album.trim() !== initialAlbum.trim()
      const genreChanged = genre.trim() !== initialGenre.trim()
      const currentExtendedJson = JSON.stringify({
        yearText: yearText.trim(),
        bpmText: bpmText.trim(),
        language: language.trim(),
        grouping: grouping.trim(),
        composer: composer.trim(),
        lyricist: lyricist.trim(),
        arranger: arranger.trim(),
        comment: comment.trim(),
      })
      const extendedChanged = currentExtendedJson !== initialExtendedJson
      const metadataDirty =
        titleChanged ||
        artistChanged ||
        albumChanged ||
        genreChanged ||
        extendedChanged
      const tagsDirty =
        JSON.stringify(songTags) !== JSON.stringify(initialSongTags)
      const cleanCustomFields = customFields
        .map((f) => ({
          key: f.key.trim().toLowerCase(),
          value: f.value.trim(),
        }))
        .filter((f) => f.key.length > 0 && f.value.length > 0)
      const customFieldsDirty =
        JSON.stringify(cleanCustomFields) !== initialCustomFieldsJson
      const lyricsDirty =
        lyrics.trim() !== initialLyrics.trim() && lyrics.trim().length > 0
      const coverDirty = coverDataUrl != null

      if (
        !metadataDirty &&
        !tagsDirty &&
        !customFieldsDirty &&
        !lyricsDirty &&
        !coverDirty
      ) {
        throw new Error('没有检测到需要保存的修改')
      }

      const notes: string[] = []

      // 1. 保存基础与扩展标准元数据（支持快速本地覆盖层 overlay 或原子写回音频本体 embedded，绝不改文件路径）
      if (metadataDirty) {
        const parsedYear = yearText.trim() ? Number(yearText.trim()) : 0
        const parsedBpm = bpmText.trim() ? Number(bpmText.trim()) : 0
        const resp = await api.PATCH('/api/library/songs/{id}/tags', {
          params: { path: { id: songId } },
          body: {
            title: titleChanged ? title.trim() || null : null,
            artist: artistChanged ? artist.trim() || null : null,
            album: albumChanged ? album.trim() || null : null,
            genre: genreChanged ? genre.trim() || null : null,
            ...(extendedChanged
              ? {
                  year: Number.isFinite(parsedYear) ? parsedYear : null,
                  bpm: Number.isFinite(parsedBpm) ? parsedBpm : null,
                  language: language.trim(),
                  grouping: grouping.trim(),
                  composer: composer.trim(),
                  lyricist: lyricist.trim(),
                  arranger: arranger.trim(),
                  comment: comment.trim(),
                }
              : {}),
            strategy: metadataStrategy,
            allow_overlay_fallback: true,
          },
        })
        const savedMeta = unwrapApiData(resp)
        if (savedMeta.storage_mode === 'overlay') {
          notes.push(
            savedMeta.used_overlay_fallback
              ? '只读曲库：基础元数据已安全回落至本地覆盖层'
              : '基础元数据已写入本地覆盖层',
          )
        } else {
          notes.push('基础元数据已原子写回音频本体')
        }
      }

      // 1.5 保存自定义标签与自定义 KV 灵活字段（快写 SQLite，不反复惊动音频文件）
      if (tagsDirty) {
        const resp = await api.PUT('/api/library/songs/{id}/custom-tags', {
          params: { path: { id: songId } },
          body: { tags: songTags },
        })
        unwrapApiData(resp)
        notes.push(`已更新 ${songTags.length} 个自定义标签`)
      }

      if (customFieldsDirty) {
        const fieldMap: Record<string, string> = {}
        for (const f of cleanCustomFields) {
          fieldMap[f.key] = f.value
        }
        const resp = await api.PUT('/api/library/songs/{id}/custom-fields', {
          params: { path: { id: songId } },
          body: { fields: fieldMap },
        })
        unwrapApiData(resp)
        notes.push(`已更新 ${cleanCustomFields.length} 项自定义字段`)
      }

      // 2. 封面与歌词按各自独立策略落盘（sidecar / follow / embedded / overlay）
      if (coverDirty || lyricsDirty) {
        const resp = await api.POST('/api/library/songs/{id}/assets', {
          params: { path: { id: songId } },
          body: {
            target: lyricsDirty ? lyricsTarget : coverTarget,
            lyrics_target: lyricsDirty ? lyricsTarget : null,
            cover_target: coverDirty ? coverTarget : null,
            allow_overlay_fallback: true,
            lyrics: lyricsDirty ? lyrics : null,
            lyrics_format:
              lyricsDirty && lyricsFormat !== 'auto' ? lyricsFormat : null,
            cover_base64: coverDataUrl,
            cover_scope: coverScope,
          },
        })
        const saved = unwrapApiData(resp)
        const modeText = (mode?: string | null, fallback?: boolean) => {
          if (mode === 'overlay') {
            return fallback ? '本地覆盖层（只读回落）' : '本地覆盖层'
          }
          if (mode === 'embedded') return '音频本体'
          return '外置 Sidecar'
        }
        if (saved.cover_updated) {
          notes.push(
            `封面已保存至${modeText(saved.cover_storage_mode, saved.cover_used_overlay_fallback)}`,
          )
        }
        if (saved.lyrics_updated) {
          const fmtSuffix = saved.lyrics_format
            ? ` (.${saved.lyrics_format})`
            : ''
          notes.push(
            `歌词已保存至${modeText(saved.lyrics_storage_mode, saved.lyrics_used_overlay_fallback)}${fmtSuffix}`,
          )
        }
      }

      return {
        summary: notes.join('；'),
        coverUpdated: coverDirty,
        isDirectoryCover:
          (coverTarget === 'sidecar' || coverTarget === 'follow') &&
          coverScope === 'directory',
      }
    },
    onSuccess: ({ summary, coverUpdated, isDirectoryCover }) => {
      if (coverUpdated) {
        bumpSongArtworkRevision(isDirectoryCover ? undefined : songId)
      }
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-albums'] })
      void queryClient.invalidateQueries({ queryKey: ['song-detail', songId] })
      void queryClient.invalidateQueries({ queryKey: ['song-lyrics', songId] })
      void queryClient.invalidateQueries({
        queryKey: ['song-artwork-meta', songId],
      })
      void queryClient.invalidateQueries({ queryKey: ['storage-overlays'] })
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      void queryClient.invalidateQueries({ queryKey: ['library', 'tags'] })
      void queryClient.invalidateQueries({
        queryKey: ['library', 'custom-field-keys'],
      })
      void queryClient.invalidateQueries({
        queryKey: ['library', 'enriched-query'],
      })
      onNotify(`✓ ${summary}`)
      onClose()
    },
    onError: (err) => {
      onNotify(`保存失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const embedAllMutation = useMutation({
    mutationFn: async () => {
      if (songId == null) throw new Error('未选择曲目')
      const api = createApiClient()
      const resp = await api.POST('/api/library/songs/{id}/embed-all', {
        params: { path: { id: songId } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['song-detail', songId] })
      onNotify(
        `✓ 已原子嵌入音频本体（含 ${res.embedded_tag_count} 个标签、${res.embedded_field_count} 项自定义字段）`,
      )
    },
    onError: (err) => {
      onNotify(
        `嵌入音频失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const addSongTag = (raw: string) => {
    const clean = normalizeSongTagDraft(raw)
    if (!clean) return
    if (!songTags.some((t) => t.toLowerCase() === clean.toLowerCase())) {
      setSongTags((prev) => [...prev, clean])
    }
    setTagDraft('')
  }

  const removeSongTag = (tag: string) => {
    setSongTags((prev) => prev.filter((x) => x !== tag))
  }

  const updateCustomField = (
    id: number,
    patch: Partial<Pick<CustomFieldDraft, 'key' | 'value'>>,
  ) => {
    setCustomFields((prev) =>
      prev.map((x) => (x.id === id ? { ...x, ...patch } : x)),
    )
  }

  const removeCustomField = (id: number) => {
    setCustomFields((prev) => prev.filter((x) => x.id !== id))
  }

  const addCustomField = () => {
    const k = newFieldKey.trim().toLowerCase()
    const v = newFieldValue.trim()
    if (!k || !v) return
    setCustomFields((prev) => [
      ...prev.filter((x) => x.key.toLowerCase() !== k),
      { id: customFieldSeqRef.current++, key: k, value: v },
    ])
    setNewFieldKey('')
    setNewFieldValue('')
  }

  const handleApplyScrapeFill = (fill: TrackScrapeFormFill) => {
    if (fill.title !== undefined) setTitle(fill.title)
    if (fill.artist !== undefined) setArtist(fill.artist)
    if (fill.album !== undefined) setAlbum(fill.album)
    if (fill.genre !== undefined) setGenre(fill.genre)
    let touchedExtended = false
    if (fill.year !== undefined) {
      setYearText(fill.year)
      touchedExtended = true
    }
    if (fill.bpm !== undefined) {
      setBpmText(fill.bpm)
      touchedExtended = true
    }
    if (fill.language !== undefined) {
      setLanguage(fill.language)
      touchedExtended = true
    }
    if (fill.grouping !== undefined) {
      setGrouping(fill.grouping)
      touchedExtended = true
    }
    if (fill.composer !== undefined) {
      setComposer(fill.composer)
      touchedExtended = true
    }
    if (fill.lyricist !== undefined) {
      setLyricist(fill.lyricist)
      touchedExtended = true
    }
    if (fill.arranger !== undefined) {
      setArranger(fill.arranger)
      touchedExtended = true
    }
    if (fill.comment !== undefined) {
      setComment(fill.comment)
      touchedExtended = true
    }
    if (touchedExtended) setShowExtendedFields(true)
    if (fill.coverDataUrl) {
      setCoverDataUrl(fill.coverDataUrl)
      setCoverFileName('scraped-cover')
      setCoverLoadFailed(false)
    }
    if (fill.lyricsText !== undefined) {
      setLyrics(fill.lyricsText)
      if (fill.lyricsFormat) setLyricsFormat(fill.lyricsFormat)
    }
  }

  return (
    <>
      <DrawerShell
        open={target != null}
        onClose={onClose}
        ariaLabel="编辑歌曲信息"
        widthClassName="w-[468px] max-w-[94vw]"
      >
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="min-w-0">
            <div className="flex items-center gap-2 font-semibold">
              <span>编辑歌曲信息</span>
              {readOnly && (
                <span
                  className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px] font-medium"
                  style={{
                    background: 'rgba(245, 158, 11, 0.14)',
                    color: '#d97706',
                  }}
                >
                  <Lock className="h-2.5 w-2.5" />
                  只读曲库
                </span>
              )}
            </div>
            <div
              className="text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              {readOnly
                ? '只读曲库保护中 · 改动自动安全落盘本地覆盖层，原文件零触碰'
                : '默认高性能不碰原文件 · 支持独立保存策略与按需单次覆盖'}
            </div>
          </div>
          <div className="flex shrink-0 items-center gap-1.5">
            {songId != null && (
              <button
                type="button"
                onClick={() => setScrapeModalOpen(true)}
                className="inline-flex h-7 items-center gap-1 rounded-md px-2.5 text-[11px] font-medium transition hover:opacity-90"
                style={{
                  background: 'var(--accent-soft)',
                  color: 'var(--accent-primary)',
                }}
              >
                <Sparkles className="h-3 w-3" />
                在线刮削
              </button>
            )}
            <button
              type="button"
              onClick={onClose}
              className="rounded p-1 hover:bg-[var(--bg-hover)]"
              aria-label="关闭歌曲信息编辑抽屉"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault()
            saveMutation.mutate()
          }}
          className="flex flex-1 flex-col gap-4 overflow-y-auto p-4"
        >
          <TagBasicAndExtendedForm
            hasMetadataOverlay={detail?.has_metadata_overlay}
            title={title}
            onTitleChange={setTitle}
            artist={artist}
            onArtistChange={setArtist}
            album={album}
            onAlbumChange={setAlbum}
            genre={genre}
            onGenreChange={setGenre}
            showExtendedFields={showExtendedFields}
            onToggleExtendedFields={() => setShowExtendedFields((v) => !v)}
            yearText={yearText}
            onYearTextChange={setYearText}
            bpmText={bpmText}
            onBpmTextChange={setBpmText}
            language={language}
            onLanguageChange={setLanguage}
            grouping={grouping}
            onGroupingChange={setGrouping}
            composer={composer}
            onComposerChange={setComposer}
            lyricist={lyricist}
            onLyricistChange={setLyricist}
            arranger={arranger}
            onArrangerChange={setArranger}
            comment={comment}
            onCommentChange={setComment}
            metadataStrategy={metadataStrategy}
            onSelectMetadataStrategy={(strategy) => {
              setUserOverrodePolicy(true)
              setMetadataStrategy(strategy)
            }}
            metadataDestHint={metadataDestHint}
          >
            <TagCustomFieldsSection
              songTags={songTags}
              tagDraft={tagDraft}
              onTagDraftChange={setTagDraft}
              tagDict={tagDict}
              onAddSongTag={addSongTag}
              onRemoveSongTag={removeSongTag}
              customFields={customFields}
              onUpdateCustomField={updateCustomField}
              onRemoveCustomField={removeCustomField}
              newFieldKey={newFieldKey}
              onNewFieldKeyChange={setNewFieldKey}
              newFieldValue={newFieldValue}
              onNewFieldValueChange={setNewFieldValue}
              onAddCustomField={addCustomField}
            />
          </TagBasicAndExtendedForm>

          <TagArtworkAndLyricsSection
            songId={songId}
            title={title}
            coverSourceKind={coverSourceKind}
            lyricsSourceKind={lyricsSourceKind}
            lyricsMetaFormat={lyricsMeta?.lyrics_format}
            coverDest={coverDest}
            lyricsDest={lyricsDest}
            coverDataUrl={coverDataUrl}
            coverFileName={coverFileName}
            coverLoadFailed={coverLoadFailed}
            onCoverLoadFailed={() => setCoverLoadFailed(true)}
            onCoverPick={handleCoverPick}
            onClearCover={() => {
              setCoverDataUrl(null)
              setCoverFileName(null)
            }}
            coverTarget={coverTarget}
            onSelectCoverTarget={(nextTarget) => {
              setUserOverrodePolicy(true)
              setCoverTarget(nextTarget)
            }}
            coverScope={coverScope}
            onCoverScopeChange={setCoverScope}
            lyricsTarget={lyricsTarget}
            onSelectLyricsTarget={(nextTarget) => {
              setUserOverrodePolicy(true)
              setLyricsTarget(nextTarget)
            }}
            lyricsFormat={lyricsFormat}
            onLyricsFormatChange={setLyricsFormat}
            lyrics={lyrics}
            onLyricsChange={setLyrics}
          />

          <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
            <button
              type="button"
              disabled={readOnly || embedAllMutation.isPending}
              title={
                readOnly
                  ? '只读曲库保护中，请先在曲库目录管理解锁写回'
                  : '将当前已保存的标准扩展字段、自定义标签与自定义 KV 原子嵌入音频文件本体'
              }
              onClick={() => embedAllMutation.mutate()}
              className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1.5 text-[11px] transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-45"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <HardDrive className="h-3.5 w-3.5" />
              <span>
                {embedAllMutation.isPending ? '嵌入中…' : '全字段嵌入音频'}
              </span>
            </button>

            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={onClose}
                className="rounded-md border px-3 py-1.5 text-xs"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                取消
              </button>
              <button
                type="submit"
                disabled={saveMutation.isPending}
                className="melo-pressable inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-55"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                <Save className="h-3.5 w-3.5" />
                <span>{saveMutation.isPending ? '保存中…' : '保存修改'}</span>
              </button>
            </div>
          </div>
        </form>
      </DrawerShell>

      <TrackScrapeModal
        open={scrapeModalOpen && songId != null}
        current={
          songId != null
            ? {
                songId,
                title,
                artist,
                album,
                genre,
                year: yearText,
                bpm: bpmText,
                language,
                grouping,
                composer,
                lyricist,
                arranger,
                comment,
                lyrics,
                durationSeconds: detail?.duration_seconds ?? null,
                hasCover:
                  artworkMeta != null && artworkMeta.source_kind !== 'none',
              }
            : null
        }
        onClose={() => setScrapeModalOpen(false)}
        onFillForm={handleApplyScrapeFill}
        onSavedDirectly={() => {
          setScrapeModalOpen(false)
        }}
        onNotify={onNotify}
      />
    </>
  )
}
