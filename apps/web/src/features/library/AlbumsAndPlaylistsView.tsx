import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Disc, ListMusic, Play, Plus } from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { coverFallbackGradient } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'

/**
 * 专辑墙视图：按本地内嵌专辑标签聚合展示。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`
 */
export function AlbumsView() {
  const { data: albums = [], isLoading } = useQuery({
    queryKey: ['library-albums'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/albums')
      return unwrapApiData(resp)
    },
  })

  return (
    <section className="flex-1 overflow-y-auto p-4">
      {isLoading ? (
        <div
          className="py-16 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          正在读取专辑墙…
        </div>
      ) : albums.length === 0 ? (
        <div
          className="py-16 text-center text-xs"
          style={{ color: 'var(--text-muted)' }}
        >
          暂无专辑数据
        </div>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fill,minmax(170px,1fr))] gap-4">
          {albums.map((album) => (
            <div
              key={album.id}
              className="rounded-[10px] border p-2.5 transition hover:border-[var(--border-strong)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="mb-2.5 flex aspect-square items-end rounded-lg p-3 text-white"
                style={{ background: coverFallbackGradient(album.title) }}
              >
                <Disc className="h-6 w-6 opacity-75" />
              </div>
              <div className="truncate font-semibold">{album.title}</div>
              <div
                className="font-mono-num mt-0.5 truncate text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                {album.year ? `${album.year} 年` : '本地无损专辑'}
              </div>
            </div>
          ))}
        </div>
      )}
    </section>
  )
}

interface PlaylistsViewProps {
  onNotify: (msg: string) => void
}

/**
 * 歌单管理视图：支持创建歌单，并一键将整个歌单作为「当前播放列表」起播。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlaylistsView({ onNotify }: PlaylistsViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)
  const [newName, setNewName] = useState('')
  const [newDesc, setNewDesc] = useState('')

  const { data: playlists = [], isLoading } = useQuery({
    queryKey: ['playlists'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists')
      return unwrapApiData(resp)
    },
  })

  const createMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists', {
        body: {
          name: newName.trim(),
          description: newDesc.trim() || null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      setNewName('')
      setNewDesc('')
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify('✓ 歌单创建成功')
    },
    onError: (err) => {
      onNotify(`创建失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const handlePlayPlaylist = async (name: string) => {
    try {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists/preview', {
        params: { query: { name } },
      })
      const preview = unwrapApiData(resp)
      const list = preview.songs.map((song) => ({
        id: song.id,
        title: song.title,
        artist: '未知艺人',
      }))
      if (list.length === 0) {
        onNotify(`歌单「${name}」当前为空`)
        return
      }
      playFromList(list, 0, `歌单 · ${name}`)
      onNotify(`开始播放歌单「${name}」（${list.length} 首）`)
    } catch (err) {
      onNotify(
        `加载歌单失败：${err instanceof Error ? err.message : String(err)}`,
      )
    }
  }

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      <form
        onSubmit={(e) => {
          e.preventDefault()
          if (newName.trim()) createMutation.mutate()
        }}
        className="flex shrink-0 flex-wrap items-center gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <input
          value={newName}
          onChange={(e) => setNewName(e.target.value)}
          placeholder="新歌单名称…"
          className="h-8 w-44 rounded-md border px-2.5 text-xs outline-none"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        <input
          value={newDesc}
          onChange={(e) => setNewDesc(e.target.value)}
          placeholder="可选：歌单简介"
          className="h-8 min-w-[200px] flex-1 rounded-md border px-2.5 text-xs outline-none"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        <button
          type="submit"
          disabled={createMutation.isPending || !newName.trim()}
          className="inline-flex h-8 items-center gap-1 rounded-md px-3 text-xs font-medium disabled:opacity-50"
          style={{
            background: 'var(--text-primary)',
            color: 'var(--bg-surface)',
          }}
        >
          <Plus className="h-3.5 w-3.5" />
          <span>新建歌单</span>
        </button>
      </form>

      <div className="flex-1 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载歌单…
          </div>
        ) : playlists.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            还没有歌单，可以在上方直接新建歌单。
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3.5">
            {playlists.map((pl) => (
              <div
                key={pl.name}
                className="flex flex-col justify-between gap-3 rounded-[10px] border p-4"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div>
                  <div className="flex items-center gap-2 font-semibold">
                    <ListMusic
                      className="h-4 w-4"
                      style={{ color: 'var(--accent-primary)' }}
                    />
                    <span className="truncate">{pl.name}</span>
                  </div>
                  <div
                    className="mt-1 text-xs"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {pl.description ||
                      (pl.kind === 'smart' ? '智能歌单' : '静态歌单')}
                  </div>
                </div>
                <div className="flex items-center justify-between pt-1">
                  <span
                    className="font-mono-num text-xs"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {pl.count} 首
                  </span>
                  <button
                    type="button"
                    onClick={() => void handlePlayPlaylist(pl.name)}
                    className="inline-flex items-center gap-1 rounded-md px-2.5 py-1 text-xs font-medium"
                    style={{
                      background: 'var(--accent-primary)',
                      color: '#fff',
                    }}
                  >
                    <Play className="h-3 w-3 fill-current" />
                    <span>播放整个歌单</span>
                  </button>
                </div>
              </div>
            ))}
          </div>
        )}
      </div>
    </section>
  )
}
