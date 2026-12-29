import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Save, ShieldAlert, X } from 'lucide-react'
import { useEffect, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { DrawerShell } from '../../components/MotionPrimitives'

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

/**
 * 右侧顶层滑出「内嵌标签编辑器」：直接修改音频文件本体标签与 LRC 歌词（`PATCH /api/library/songs/{id}/tags`）。
 * 依托 `DrawerShell`（`z-[60]`），可直接叠加在沉浸歌词页之上，编辑或关闭后仍停留在当前页面。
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

  // 打开抽屉时先用列表/播放态已知元数据立即回填，随后合并服务端详情中的最新标题与内嵌歌词
  useEffect(() => {
    if (!target) return
    setTitle(target.title ?? '')
    setArtist(target.artist ?? '')
    setAlbum(target.album ?? '')
    setGenre('')
    setLyrics('')
  }, [target])

  useEffect(() => {
    if (!detail) return
    setTitle(detail.title)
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

  return (
    <DrawerShell
      open={target != null}
      onClose={onClose}
      ariaLabel="内嵌标签编辑器"
      widthClassName="w-96 max-w-[94vw]"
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
    </DrawerShell>
  )
}
