import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Save, ShieldAlert, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'

interface TagEditorDrawerProps {
  songId: number | null
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 右侧滑出「内嵌标签编辑器」：直接修改音频文件本体标签与 LRC 歌词（`PATCH /api/library/songs/{id}/tags`）。
 *
 * # 参数
 * - `songId`：正在编辑的歌曲 ID（`null` 时关闭）
 * - `onClose`：关闭回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function TagEditorDrawer({
  songId,
  onClose,
  onNotify,
}: TagEditorDrawerProps) {
  const queryClient = useQueryClient()
  const [title, setTitle] = useState('')
  const [artist, setArtist] = useState('')
  const [album, setAlbum] = useState('')
  const [genre, setGenre] = useState('')
  const [lyrics, setLyrics] = useState('')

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

  useEffect(() => {
    if (!detail) return
    setTitle(detail.title)
    setArtist('')
    setAlbum('')
    setGenre('')
    setLyrics(detail.lyrics ?? '')
  }, [detail])

  const saveMutation = useMutation({
    mutationFn: async () => {
      if (songId == null) throw new Error('未选择曲目')
      const api = createApiClient()
      const resp = await api.PATCH('/api/library/songs/{id}/tags', {
        params: { path: { id: songId } },
        body: {
          title: title.trim() || null,
          artist: artist.trim() || null,
          album: album.trim() || null,
          genre: genre.trim() || null,
          lyrics: lyrics.trim() ? lyrics : null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['song-detail', songId] })
      void queryClient.invalidateQueries({ queryKey: ['song-lyrics', songId] })
      onNotify('✓ 已原子写回音频文件本体并通过 lofty 回读校验')
      onClose()
    },
    onError: (err) => {
      onNotify(`写回失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  if (songId == null) return null

  return (
    <aside
      className="fixed top-[52px] right-0 bottom-[76px] z-40 flex w-96 max-w-[94vw] flex-col border-l"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-strong)',
        boxShadow: 'var(--shadow-overlay)',
      }}
      aria-label="内嵌标签编辑器"
    >
      <div
        className="flex items-center justify-between border-b px-4 py-3"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div>
          <div className="font-semibold">内嵌标签编辑（文件即真源）</div>
          <div
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            临时文件写入 → lofty 回读校验 → 原子替换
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
        <div
          className="flex items-start gap-2 rounded-md border p-2.5 text-[11.5px]"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <ShieldAlert className="mt-0.5 h-3.5 w-3.5 shrink-0" />
          <span>
            仅填写需要更新的字段（留空保持原值）；开启{' '}
            <code className="font-mono-num">library.read_only = true</code>{' '}
            时将被后端 403 安全拦截。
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
            艺人（留空保持原值）
          </span>
          <input
            value={artist}
            onChange={(e) => setArtist(e.target.value)}
            placeholder="输入新艺人名覆盖…"
            className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>

        <div className="grid grid-cols-2 gap-2">
          <label className="flex flex-col gap-1">
            <span
              className="text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              专辑（留空保持原值）
            </span>
            <input
              value={album}
              onChange={(e) => setAlbum(e.target.value)}
              className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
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
              流派（留空保持原值）
            </span>
            <input
              value={genre}
              onChange={(e) => setGenre(e.target.value)}
              className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </label>
        </div>

        <label className="flex flex-1 flex-col gap-1">
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            内嵌歌词（支持 `[mm:ss.xx]` 时间轴 LRC）
          </span>
          <textarea
            value={lyrics}
            onChange={(e) => setLyrics(e.target.value)}
            rows={8}
            className="font-mono-num flex-1 rounded-md border p-2.5 text-[11.5px] outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>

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
            className="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Save className="h-3.5 w-3.5" />
            <span>
              {saveMutation.isPending ? '写回校验中…' : '原子写回文件'}
            </span>
          </button>
        </div>
      </form>
    </aside>
  )
}
