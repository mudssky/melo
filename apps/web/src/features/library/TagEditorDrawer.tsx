import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  FileText,
  HardDrive,
  ImagePlus,
  Layers,
  Lock,
  Save,
  ShieldAlert,
  Sparkles,
  Tag,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  bumpSongArtworkRevision,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'
import { DrawerShell } from '../../components/MotionPrimitives'

type AssetSaveTarget = components['schemas']['AssetSaveTarget']
type MetadataSaveStrategy = components['schemas']['MetadataSaveStrategy']
type SaveCoverScope = components['schemas']['SaveCoverScope']

export interface TagEditTarget {
  id: number
  title?: string
  artist?: string | null
  album?: string | null
}

interface TagEditorDrawerProps {
  target: TagEditTarget | null
  onClose: () => void
  onNotify: (msg: string) => void
}

const METADATA_STRATEGY_OPTIONS: readonly {
  id: MetadataSaveStrategy
  label: string
  icon: typeof Layers
}[] = [
  { id: 'overlay', label: '本地覆盖层', icon: Layers },
  { id: 'embedded', label: '写入音频本体', icon: HardDrive },
]

const ASSET_TARGET_OPTIONS: readonly {
  id: AssetSaveTarget
  label: string
  icon: typeof FileText
}[] = [
  { id: 'sidecar', label: '外置 Sidecar', icon: FileText },
  { id: 'follow', label: '智能跟随', icon: Sparkles },
  { id: 'embedded', label: '写入本体', icon: HardDrive },
  { id: 'overlay', label: '本地覆盖层', icon: Layers },
]

const LYRICS_FORMAT_OPTIONS: readonly { value: string; label: string }[] = [
  { value: 'auto', label: '自动识别格式' },
  { value: 'lrc', label: '.lrc（标准时间轴）' },
  { value: 'ttml', label: '.ttml（Apple 逐字）' },
  { value: 'qrc', label: '.qrc（QQ 逐字）' },
  { value: 'yrc', label: '.yrc（网易云逐字）' },
  { value: 'eslrc', label: '.eslrc（增强逐字）' },
  { value: 'txt', label: '.txt（纯文本）' },
]

/**
 * 格式化基础元数据当前来源文案。
 *
 * # 参数
 * - `hasOverlay`：是否存在尚未写回音频本体的 SQLite 覆盖层
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatMetadataSourceLabel(hasOverlay?: boolean): string {
  return hasOverlay ? '本地覆盖层（待同步）' : '音频内嵌'
}

/**
 * 格式化封面当前来源文案。
 *
 * # 参数
 * - `kind`：后端返回的封面 `source_kind`
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatArtworkSourceLabel(kind?: string | null): string {
  switch (kind) {
    case 'sidecar':
      return '外置 Sidecar'
    case 'embedded':
      return '音频内嵌'
    case 'overlay':
      return '本地覆盖层'
    default:
      return '暂无封面'
  }
}

/**
 * 格式化歌词当前来源文案。
 *
 * # 参数
 * - `kind`：后端返回的 `lyrics_source_kind`
 * - `fmt`：可选歌词格式扩展名
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatLyricsSourceLabel(
  kind?: string | null,
  fmt?: string | null,
): string {
  const fmtBadge = fmt ? ` · .${fmt}` : ''
  switch (kind) {
    case 'sidecar':
      return `外置 Sidecar${fmtBadge}`
    case 'embedded':
      return `音频内嵌${fmtBadge}`
    case 'overlay':
      return `本地覆盖层${fmtBadge}`
    case 'provider':
      return `在线缓存${fmtBadge}`
    default:
      return '暂无歌词'
  }
}

/**
 * 依据所选策略、当前来源与只读状态推导封面/歌词的实际落盘目标与提示文案。
 *
 * # 参数
 * - `strategy`：当前选中的保存策略
 * - `currentSourceKind`：当前资产来源类型
 * - `readOnly`：所在曲库是否处于只读保护
 *
 * # 返回值
 * - `{ resolved: 'sidecar' | 'embedded' | 'overlay' | 'blocked'; label: string }`
 */
export function resolveEffectiveAssetDestination(
  strategy: AssetSaveTarget,
  currentSourceKind: string | null | undefined,
  readOnly: boolean,
): { resolved: 'sidecar' | 'embedded' | 'overlay' | 'blocked'; label: string } {
  if (strategy === 'overlay') {
    return { resolved: 'overlay', label: '本地覆盖层（不修改原曲库）' }
  }
  if (strategy === 'embedded') {
    if (readOnly) {
      return {
        resolved: 'blocked',
        label: '只读曲库拦截（请切换外置 / 智能跟随 / 覆盖层）',
      }
    }
    return { resolved: 'embedded', label: '原子写回音频本体' }
  }
  if (strategy === 'sidecar') {
    if (readOnly) {
      return {
        resolved: 'overlay',
        label: '只读曲库自动回落 → 本地覆盖层',
      }
    }
    return { resolved: 'sidecar', label: '外置 Sidecar 文件' }
  }
  // follow
  const preferred =
    currentSourceKind === 'embedded'
      ? 'embedded'
      : currentSourceKind === 'overlay'
        ? 'overlay'
        : 'sidecar'
  if (preferred === 'overlay') {
    return { resolved: 'overlay', label: '智能跟随 → 本地覆盖层' }
  }
  if (readOnly) {
    return {
      resolved: 'overlay',
      label: '智能跟随（只读自动回落）→ 本地覆盖层',
    }
  }
  return preferred === 'embedded'
    ? { resolved: 'embedded', label: '智能跟随 → 音频内嵌' }
    : { resolved: 'sidecar', label: '智能跟随 → 外置 Sidecar' }
}

/**
 * 推导基础元数据本次保存的实际落盘文案。
 *
 * # 参数
 * - `strategy`：当前选中的基础元数据策略
 * - `readOnly`：所在曲库是否处于只读保护
 *
 * # 返回值
 * - `string`：落盘说明
 */
export function resolveEffectiveMetadataDestination(
  strategy: MetadataSaveStrategy,
  readOnly: boolean,
): string {
  if (strategy === 'overlay') {
    return '写入 SQLite 本地覆盖层（毫秒级、不改原文件，可随时批量写回）'
  }
  if (readOnly) {
    return '只读曲库自动安全回落 → 本地覆盖层（零修改原音频）'
  }
  return '原子写回音频本体（临时文件 → 回读校验 → 原子替换）'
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
  const fileInputRef = useRef<HTMLInputElement | null>(null)

  const [title, setTitle] = useState('')
  const [artist, setArtist] = useState('')
  const [album, setAlbum] = useState('')
  const [genre, setGenre] = useState('')
  const [lyrics, setLyrics] = useState('')

  const [initialTitle, setInitialTitle] = useState('')
  const [initialArtist, setInitialArtist] = useState('')
  const [initialAlbum, setInitialAlbum] = useState('')
  const [initialGenre, setInitialGenre] = useState('')
  const [initialLyrics, setInitialLyrics] = useState('')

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
  }, [detail])

  const handleCoverPick = (file: File | undefined) => {
    if (!file) return
    if (file.size > 10 * 1024 * 1024) {
      onNotify('封面图片超过 10 MiB 上限，请压缩后再试')
      return
    }
    const reader = new FileReader()
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        setCoverDataUrl(reader.result)
        setCoverFileName(file.name)
        setCoverLoadFailed(false)
      }
    }
    reader.readAsDataURL(file)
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
      const metadataDirty =
        titleChanged || artistChanged || albumChanged || genreChanged
      const lyricsDirty =
        lyrics.trim() !== initialLyrics.trim() && lyrics.trim().length > 0
      const coverDirty = coverDataUrl != null

      if (!metadataDirty && !lyricsDirty && !coverDirty) {
        throw new Error('没有检测到需要保存的修改')
      }

      const notes: string[] = []

      // 1. 保存基础元数据（支持快速本地覆盖层 overlay 或原子写回音频本体 embedded，绝不改文件路径）
      if (metadataDirty) {
        const resp = await api.PATCH('/api/library/songs/{id}/tags', {
          params: { path: { id: songId } },
          body: {
            title: titleChanged ? title.trim() || null : null,
            artist: artistChanged ? artist.trim() || null : null,
            album: albumChanged ? album.trim() || null : null,
            genre: genreChanged ? genre.trim() || null : null,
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
      onNotify(`✓ ${summary}`)
      onClose()
    },
    onError: (err) => {
      onNotify(`保存失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  return (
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
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
          aria-label="关闭歌曲信息编辑抽屉"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault()
          saveMutation.mutate()
        }}
        className="flex flex-1 flex-col gap-4 overflow-y-auto p-4"
      >
        {/* 分区一：基础元数据（标题 / 艺人 / 专辑 / 流派） */}
        <section
          className="space-y-2.5 rounded-lg border p-3"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-1.5 text-xs font-semibold">
              <Tag
                className="h-3.5 w-3.5"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>基础元数据（标题 / 艺人 / 专辑 / 流派）</span>
            </div>
            <span
              className="rounded px-1.5 py-0.5 text-[10.5px] font-medium"
              style={{
                background: detail?.has_metadata_overlay
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                color: detail?.has_metadata_overlay
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              当前来源：
              {formatMetadataSourceLabel(detail?.has_metadata_overlay)}
            </span>
          </div>

          <label className="flex flex-col gap-1">
            <span
              className="text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              标题
            </span>
            <input
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </label>

          <div className="grid grid-cols-3 gap-2">
            <label className="flex flex-col gap-1">
              <span
                className="text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                艺人
              </span>
              <input
                value={artist}
                onChange={(e) => setArtist(e.target.value)}
                placeholder="保持原值"
                className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </label>
            <label className="flex flex-col gap-1">
              <span
                className="text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                专辑
              </span>
              <input
                value={album}
                onChange={(e) => setAlbum(e.target.value)}
                placeholder="保持原值"
                className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </label>
            <label className="flex flex-col gap-1">
              <span
                className="text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                流派
              </span>
              <input
                value={genre}
                onChange={(e) => setGenre(e.target.value)}
                placeholder="保持原值"
                className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </label>
          </div>

          <div className="space-y-1.5 pt-0.5">
            <div className="flex items-center justify-between text-[11px]">
              <span style={{ color: 'var(--text-muted)' }}>
                本次元数据保存策略
              </span>
              <span style={{ color: 'var(--text-muted)' }}>
                绝不重命名或移动磁盘路径
              </span>
            </div>
            <div className="grid grid-cols-2 gap-1.5">
              {METADATA_STRATEGY_OPTIONS.map((opt) => {
                const active = metadataStrategy === opt.id
                const Icon = opt.icon
                return (
                  <button
                    key={opt.id}
                    type="button"
                    aria-pressed={active}
                    onClick={() => {
                      setUserOverrodePolicy(true)
                      setMetadataStrategy(opt.id)
                    }}
                    className="melo-pressable flex items-center justify-center gap-1 rounded-md border py-1.5 text-[11px] font-medium"
                    style={{
                      background: active
                        ? 'var(--accent-soft)'
                        : 'var(--bg-surface)',
                      borderColor: active
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    <Icon className="h-3 w-3 shrink-0" />
                    <span>{opt.label}</span>
                  </button>
                )
              })}
            </div>
            <div
              className="flex items-start gap-1.5 rounded border px-2 py-1 text-[10.5px]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <ShieldAlert className="mt-0.5 h-3 w-3 shrink-0 opacity-75" />
              <span>落盘目标：{metadataDestHint}</span>
            </div>
          </div>
        </section>

        {/* 分区二：封面与歌词（独立保存策略） */}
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
                {formatLyricsSourceLabel(
                  lyricsSourceKind,
                  lyricsMeta?.lyrics_format,
                )}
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
                    onError={() => setCoverLoadFailed(true)}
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
                    onChange={(e) => handleCoverPick(e.target.files?.[0])}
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
                      onClick={() => {
                        setCoverDataUrl(null)
                        setCoverFileName(null)
                      }}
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
              <div
                className="text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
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
                      onClick={() => {
                        setUserOverrodePolicy(true)
                        setCoverTarget(opt.id)
                      }}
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
                    setCoverScope(e.target.value as SaveCoverScope)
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
                <span style={{ color: 'var(--text-muted)' }}>
                  本次歌词保存策略
                </span>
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
                      onClick={() => {
                        setUserOverrodePolicy(true)
                        setLyricsTarget(opt.id)
                      }}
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
                  onChange={(e) => setLyricsFormat(e.target.value)}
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
                onChange={(e) => setLyrics(e.target.value)}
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

        <div className="flex justify-end gap-2 pt-1">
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
      </form>
    </DrawerShell>
  )
}
