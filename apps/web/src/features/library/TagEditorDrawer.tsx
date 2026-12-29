import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  FileText,
  HardDrive,
  ImagePlus,
  Layers,
  Save,
  ShieldAlert,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'
import { DrawerShell } from '../../components/MotionPrimitives'

type AssetSaveTarget = components['schemas']['AssetSaveTarget']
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

const TARGET_OPTIONS: readonly {
  id: AssetSaveTarget
  label: string
  hint: string
  icon: typeof FileText
}[] = [
  {
    id: 'sidecar',
    label: '旁置 Sidecar',
    hint: '推荐：写入同目录独立文件；若曲库只读则自动安全保存至本地覆盖层',
    icon: FileText,
  },
  {
    id: 'embedded',
    label: '写入音频本体',
    hint: '临时文件写入 → lofty 回读校验 → 原子替换（受只读保护拦截）',
    icon: HardDrive,
  },
  {
    id: 'overlay',
    label: '本地覆盖层',
    hint: '仅存于 Melo 数据目录，对原曲库文件夹零修改',
    icon: Layers,
  },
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

function formatLyricsSourceLabel(kind?: string, fmt?: string | null): string {
  const fmtBadge = fmt ? ` · .${fmt}` : ''
  switch (kind) {
    case 'sidecar':
      return `旁置 Sidecar${fmtBadge}`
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
 * 右侧顶层滑出「标签、封面与歌词编辑器」：
 * - 元数据字段（标题/艺人/专辑/流派）仍走音频本体原子写回（`PATCH /api/library/songs/{id}/tags`）；
 * - 封面与歌词支持按需选择保存为「旁置 Sidecar」（只读曲库自动回退本地覆盖层）、「写入音频本体」或「本地覆盖层」
 *   （`POST /api/library/songs/{id}/assets`），完整兼容 `.ttml/.yrc/.qrc/.eslrc/.lrc/.txt`。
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
  const [initialLyrics, setInitialLyrics] = useState('')

  const [assetTarget, setAssetTarget] = useState<AssetSaveTarget>('sidecar')
  const [lyricsFormat, setLyricsFormat] = useState('auto')
  const [coverScope, setCoverScope] = useState<SaveCoverScope>('track')
  const [coverDataUrl, setCoverDataUrl] = useState<string | null>(null)
  const [coverFileName, setCoverFileName] = useState<string | null>(null)
  const [coverLoadFailed, setCoverLoadFailed] = useState(false)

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
    setTitle(t)
    setInitialTitle(t)
    setArtist(target.artist ?? '')
    setAlbum(target.album ?? '')
    setGenre('')
    setLyrics('')
    setInitialLyrics('')
    setAssetTarget('sidecar')
    setLyricsFormat('auto')
    setCoverScope('track')
    setCoverDataUrl(null)
    setCoverFileName(null)
    setCoverLoadFailed(false)
  }, [target])

  useEffect(() => {
    if (!detail) return
    setTitle(detail.title)
    setInitialTitle(detail.title)
    const rawLyrics = detail.lyrics ?? ''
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

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (songId == null) throw new Error('未选择曲目')
      const api = createApiClient()

      const titleChanged = title.trim() !== initialTitle.trim()
      const metadataDirty =
        titleChanged ||
        artist.trim() !== (target?.artist ?? '').trim() ||
        album.trim() !== (target?.album ?? '').trim() ||
        genre.trim().length > 0
      const lyricsDirty =
        lyrics.trim() !== initialLyrics.trim() && lyrics.trim().length > 0
      const coverDirty = coverDataUrl != null

      if (!metadataDirty && !lyricsDirty && !coverDirty) {
        throw new Error('没有检测到需要保存的修改')
      }

      const notes: string[] = []

      // 1. 音频内嵌基础标签（标题/艺人/专辑/流派）仍走原子标签写回
      if (metadataDirty) {
        const resp = await api.PATCH('/api/library/songs/{id}/tags', {
          params: { path: { id: songId } },
          body: {
            title: title.trim() || null,
            artist: artist.trim() || null,
            album: album.trim() || null,
            genre: genre.trim() || null,
            lyrics: assetTarget === 'embedded' && lyricsDirty ? lyrics : null,
          },
        })
        unwrapApiData(resp)
        notes.push('元数据已原子写回音频本体')
      }

      // 2. 封面或歌词保存（支持 Sidecar / 音频本体 / 本地覆盖层）
      const needAssetCall =
        coverDirty ||
        (lyricsDirty && !(metadataDirty && assetTarget === 'embedded'))
      if (needAssetCall) {
        const resp = await api.POST('/api/library/songs/{id}/assets', {
          params: { path: { id: songId } },
          body: {
            target: assetTarget,
            allow_overlay_fallback: true,
            lyrics: lyricsDirty ? lyrics : null,
            lyrics_format:
              lyricsDirty && lyricsFormat !== 'auto' ? lyricsFormat : null,
            cover_base64: coverDataUrl,
            cover_scope: coverScope,
          },
        })
        const saved = unwrapApiData(resp)
        if (saved.storage_mode === 'overlay') {
          notes.push(
            saved.used_overlay_fallback
              ? '只读曲库：封面/歌词已安全保存至本地覆盖层（原曲库零修改）'
              : '封面/歌词已保存至本地覆盖层',
          )
        } else if (saved.storage_mode === 'sidecar') {
          notes.push(
            `已保存为旁置 Sidecar${saved.lyrics_format ? ` (.${saved.lyrics_format})` : ''}`,
          )
        } else {
          notes.push('封面/歌词已原子内嵌至音频本体')
        }
      }

      return notes.join('；')
    },
    onSuccess: (summary) => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-albums'] })
      void queryClient.invalidateQueries({ queryKey: ['song-detail', songId] })
      void queryClient.invalidateQueries({ queryKey: ['song-lyrics', songId] })
      void queryClient.invalidateQueries({
        queryKey: ['song-artwork-meta', songId],
      })
      onNotify(`✓ ${summary}`)
      onClose()
    },
    onError: (err) => {
      onNotify(`保存失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const activeTargetMeta =
    TARGET_OPTIONS.find((opt) => opt.id === assetTarget) ?? TARGET_OPTIONS[0]

  return (
    <DrawerShell
      open={target != null}
      onClose={onClose}
      ariaLabel="标签、封面与歌词编辑器"
      widthClassName="w-[440px] max-w-[94vw]"
    >
      <div
        className="flex items-center justify-between border-b px-4 py-3"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div>
          <div className="font-semibold">标签、封面与歌词编辑</div>
          <div
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            默认 Sidecar 优先 · 支持逐字歌词与只读本地覆盖层
          </div>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
          aria-label="关闭标签编辑器"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      <form
        onSubmit={(e) => {
          e.preventDefault()
          saveMutation.mutate()
        }}
        className="flex flex-1 flex-col gap-3 overflow-y-auto p-4"
      >
        {/* 当前来源摘要 + 封面上传预览 */}
        <div
          className="flex items-center gap-3 rounded-lg border p-2.5"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div
            className="relative flex h-16 w-16 shrink-0 items-center justify-center overflow-hidden rounded-lg border"
            style={{
              background: 'var(--bg-surface)',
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

          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
              <span
                className="rounded px-1.5 py-0.5 font-medium"
                style={{
                  background: 'var(--bg-surface)',
                  color: 'var(--text-secondary)',
                }}
              >
                封面：{artworkMeta?.source_kind ?? '未检测'}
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
                  lyricsMeta?.lyrics_source_kind ?? detail?.lyrics_source_kind,
                  lyricsMeta?.lyrics_format,
                )}
              </span>
            </div>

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
                  background: 'var(--bg-surface)',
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
          </div>
        </div>

        {/* 封面与歌词保存方式选择 */}
        <div className="space-y-1.5">
          <div
            className="text-[11px] font-medium"
            style={{ color: 'var(--text-secondary)' }}
          >
            封面与歌词保存位置
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {TARGET_OPTIONS.map((opt) => {
              const active = assetTarget === opt.id
              const Icon = opt.icon
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => setAssetTarget(opt.id)}
                  className="melo-pressable flex items-center justify-center gap-1 rounded-md border py-1.5 text-[11.5px] font-medium"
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
                  <Icon className="h-3.5 w-3.5 shrink-0" />
                  <span>{opt.label}</span>
                </button>
              )
            })}
          </div>
          <div
            className="flex items-start gap-1.5 rounded-md border px-2.5 py-1.5 text-[11px]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0 opacity-80" />
            <span>{activeTargetMeta.hint}</span>
          </div>

          {assetTarget === 'sidecar' && (
            <div className="grid grid-cols-2 gap-2">
              <label className="flex flex-col gap-1">
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  歌词文件格式
                </span>
                <select
                  value={lyricsFormat}
                  onChange={(e) => setLyricsFormat(e.target.value)}
                  className="h-7 rounded-md border px-2 text-[11px] outline-none"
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
              <label className="flex flex-col gap-1">
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  封面命名范围
                </span>
                <select
                  value={coverScope}
                  onChange={(e) =>
                    setCoverScope(e.target.value as SaveCoverScope)
                  }
                  className="h-7 rounded-md border px-2 text-[11px] outline-none"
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
            </div>
          )}
        </div>

        {/* 歌词正文 */}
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
            rows={7}
            placeholder="粘贴 LRC、TTML、QRC、YRC 或纯文本歌词…"
            className="font-mono-num min-h-[140px] flex-1 rounded-md border p-2.5 text-[11.5px] outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>

        {/* 基础元数据标签（仅修改时才写回音频本体） */}
        <div
          className="space-y-2 border-t pt-2.5"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div
            className="text-[11px] font-medium"
            style={{ color: 'var(--text-muted)' }}
          >
            基础内嵌标签（仅修改时写回音频本体）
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
                background: 'var(--bg-elevated)',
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
                  background: 'var(--bg-elevated)',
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
                  background: 'var(--bg-elevated)',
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
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </label>
          </div>
        </div>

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
            <span>
              {saveMutation.isPending
                ? '保存中…'
                : assetTarget === 'embedded'
                  ? '原子写回文件'
                  : assetTarget === 'overlay'
                    ? '保存至覆盖层'
                    : '保存修改'}
            </span>
          </button>
        </div>
      </form>
    </DrawerShell>
  )
}
