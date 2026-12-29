import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Copy,
  Disc,
  Download,
  FolderOpen,
  Layers,
  ListMusic,
  Play,
  Plus,
  Sparkles,
  Trash2,
  Upload,
} from 'lucide-react'
import { useState } from 'react'
import {
  createApiClient,
  downloadPlaylistExport,
  type ExportPathMode,
  PLAYLIST_EXPORT_FORMATS,
  type PlaylistFileFormat,
  type PlaylistSummary,
  unwrapApiData,
} from '../../api/client'
import { coverFallbackGradient, formatDuration } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import { PlaylistImportModal } from './PlaylistImportModal'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from './PreferenceControls'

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
 * 歌单管理视图：统一管理静态歌单、文件夹动态歌单与智能歌单，支持 5 格式导入/导出、文件夹递归切换与静态快照。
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
  const prefMutation = useSongPreferenceMutation(onNotify)

  const [newName, setNewName] = useState('')
  const [newDesc, setNewDesc] = useState('')
  const [importOpen, setImportOpen] = useState(false)
  const [selectedName, setSelectedName] = useState<string | null>(null)
  const [exportMenuFor, setExportMenuFor] = useState<string | null>(null)
  const [exportPathMode, setExportPathMode] =
    useState<ExportPathMode>('relative')

  const { data: playlists = [], isLoading } = useQuery({
    queryKey: ['playlists'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists')
      return unwrapApiData(resp)
    },
  })

  const { data: selectedDetail, isLoading: detailLoading } = useQuery({
    queryKey: ['playlist-detail', selectedName],
    enabled: Boolean(selectedName),
    queryFn: async () => {
      if (!selectedName) return null
      const api = createApiClient()
      const resp = await api.GET('/api/playlists/{name}', {
        params: { path: { name: selectedName } },
      })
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

  const deleteMutation = useMutation({
    mutationFn: async (name: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/playlists/{name}', {
        params: { path: { name } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      if (selectedName === res.name) setSelectedName(null)
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      onNotify(`已删除歌单「${res.name}」`)
    },
    onError: (err) => {
      onNotify(`删除失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const toggleRecursiveMutation = useMutation({
    mutationFn: async (input: { name: string; recursive: boolean }) => {
      const api = createApiClient()
      const resp = await api.PATCH('/api/playlists/{name}/folder', {
        params: { path: { name: input.name } },
        body: { recursive: input.recursive },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({
        queryKey: ['playlist-detail', res.name],
      })
      onNotify(
        `✓ 「${res.name}」已切换为${res.folder_spec.recursive ? '递归包含子目录' : '仅当前目录'}`,
      )
    },
    onError: (err) => {
      onNotify(
        `更新规则失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const snapshotMutation = useMutation({
    mutationFn: async (sourceName: string) => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/{name}/snapshot', {
        params: { path: { name: sourceName } },
        body: {},
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已另存为静态歌单「${res.name}」（${res.count} 首）`)
    },
    onError: (err) => {
      onNotify(
        `另存快照失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const handlePlayPlaylist = async (name: string, startIndex = 0) => {
    try {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists/preview', {
        params: { query: { name } },
      })
      const preview = unwrapApiData(resp)
      const list = preview.songs.map((song) => ({
        id: song.id,
        title: song.title,
        artist: song.artist || '未知艺人',
        durationSeconds: song.duration_seconds ?? null,
        isFavorite: Boolean(song.is_favorite),
        rating: song.rating ?? 0,
      }))
      if (list.length === 0) {
        onNotify(`歌单「${name}」当前为空`)
        return
      }
      playFromList(list, startIndex, `歌单 · ${name}`)
      onNotify(`开始播放歌单「${name}」（${list.length} 首）`)
    } catch (err) {
      onNotify(
        `加载歌单失败：${err instanceof Error ? err.message : String(err)}`,
      )
    }
  }

  const handleExport = async (
    name: string,
    format: PlaylistFileFormat,
    pathMode: ExportPathMode,
  ) => {
    setExportMenuFor(null)
    try {
      const saved = await downloadPlaylistExport(name, format, pathMode)
      onNotify(`✓ 已导出 ${saved}`)
    } catch (err) {
      onNotify(`导出失败：${err instanceof Error ? err.message : String(err)}`)
    }
  }

  const renderKindBadge = (pl: PlaylistSummary) => {
    if (pl.kind === 'folder') {
      return (
        <span
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
          style={{
            background: 'var(--accent-soft)',
            color: 'var(--accent-primary)',
          }}
        >
          <FolderOpen className="h-3 w-3" />
          文件夹
        </span>
      )
    }
    if (pl.kind === 'smart') {
      return (
        <span
          className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
          style={{
            background: 'var(--bg-elevated)',
            color: 'var(--text-secondary)',
          }}
        >
          <Sparkles className="h-3 w-3" />
          智能
        </span>
      )
    }
    return (
      <span
        className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
        style={{
          background: 'var(--bg-elevated)',
          color: 'var(--text-muted)',
        }}
      >
        静态
      </span>
    )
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
          className="h-8 min-w-[180px] flex-1 rounded-md border px-2.5 text-xs outline-none"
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
        <button
          type="button"
          onClick={() => setImportOpen(true)}
          className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-strong)',
            color: 'var(--text-primary)',
          }}
        >
          <Upload className="h-3.5 w-3.5" />
          <span>导入歌单</span>
        </button>
      </form>

      <div className="flex min-h-0 flex-1 overflow-hidden">
        {/* 左侧歌单卡片网格 */}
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
              还没有歌单，可以在上方新建、导入，或到「文件夹」页一键固定曲库目录。
            </div>
          ) : (
            <div className="grid grid-cols-[repeat(auto-fill,minmax(265px,1fr))] gap-3.5">
              {playlists.map((pl) => {
                const isSelected = selectedName === pl.name
                const exportOpen = exportMenuFor === pl.name
                return (
                  <div
                    key={pl.name}
                    className="relative flex flex-col justify-between gap-3 rounded-[10px] border p-4 transition hover:border-[var(--border-strong)]"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: isSelected
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                    }}
                  >
                    <div>
                      <div className="flex items-center justify-between gap-2">
                        <button
                          type="button"
                          onClick={() =>
                            setSelectedName(isSelected ? null : pl.name)
                          }
                          className="flex min-w-0 flex-1 items-center gap-2 text-left font-semibold hover:opacity-80"
                        >
                          {pl.kind === 'folder' ? (
                            <FolderOpen
                              className="h-4 w-4 shrink-0"
                              style={{ color: 'var(--accent-primary)' }}
                            />
                          ) : (
                            <ListMusic
                              className="h-4 w-4 shrink-0"
                              style={{ color: 'var(--accent-primary)' }}
                            />
                          )}
                          <span className="truncate">{pl.name}</span>
                        </button>
                        {renderKindBadge(pl)}
                      </div>

                      <div
                        className="mt-1.5 truncate text-xs"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {pl.kind === 'folder' && pl.folder_spec
                          ? `目录：${pl.folder_spec.relative_dir || '/'}（${pl.folder_spec.recursive ? '含子目录' : '仅当前层'}）`
                          : pl.description ||
                            (pl.kind === 'smart' ? '智能规则歌单' : '静态歌单')}
                      </div>
                    </div>

                    <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                      <span
                        className="font-mono-num text-xs"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {pl.count} 首
                      </span>

                      <div className="flex items-center gap-1">
                        {pl.kind === 'folder' && pl.folder_spec && (
                          <button
                            type="button"
                            disabled={toggleRecursiveMutation.isPending}
                            onClick={() =>
                              toggleRecursiveMutation.mutate({
                                name: pl.name,
                                recursive: !pl.folder_spec?.recursive,
                              })
                            }
                            title={
                              pl.folder_spec.recursive
                                ? '当前递归包含子目录，点击切换为仅当前层'
                                : '当前仅包含当前层，点击切换为递归包含子目录'
                            }
                            className="rounded border p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: pl.folder_spec.recursive
                                ? 'var(--accent-primary)'
                                : 'var(--text-muted)',
                            }}
                          >
                            <Layers className="h-3.5 w-3.5" />
                          </button>
                        )}

                        {(pl.kind === 'folder' || pl.kind === 'smart') && (
                          <button
                            type="button"
                            disabled={snapshotMutation.isPending}
                            onClick={() => snapshotMutation.mutate(pl.name)}
                            title="另存为可自由编辑的静态歌单快照"
                            aria-label={`将 ${pl.name} 另存为静态歌单`}
                            className="rounded border p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Copy className="h-3.5 w-3.5" />
                          </button>
                        )}

                        {/* 5 格式导出按钮 */}
                        <div className="relative">
                          <button
                            type="button"
                            onClick={() =>
                              setExportMenuFor(exportOpen ? null : pl.name)
                            }
                            title="导出歌单（M3U8 / JSON / PLS / XSPF / CSV）"
                            aria-label={`导出 ${pl.name}`}
                            className="rounded border p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: exportOpen
                                ? 'var(--accent-primary)'
                                : 'var(--border-subtle)',
                              color: exportOpen
                                ? 'var(--accent-primary)'
                                : 'var(--text-secondary)',
                            }}
                          >
                            <Download className="h-3.5 w-3.5" />
                          </button>
                          {exportOpen && (
                            <div
                              className="absolute right-0 bottom-9 z-30 w-56 rounded-lg border p-2 text-xs shadow-lg"
                              style={{
                                background: 'var(--bg-surface)',
                                borderColor: 'var(--border-strong)',
                              }}
                            >
                              <div
                                className="mb-1.5 flex items-center justify-between border-b pb-1.5 text-[11px]"
                                style={{ borderColor: 'var(--border-subtle)' }}
                              >
                                <span style={{ color: 'var(--text-muted)' }}>
                                  路径模式
                                </span>
                                <div className="flex gap-1">
                                  {(
                                    [
                                      ['relative', '相对'],
                                      ['absolute', '绝对'],
                                    ] as const
                                  ).map(([mode, label]) => (
                                    <button
                                      key={mode}
                                      type="button"
                                      onClick={() => setExportPathMode(mode)}
                                      className="rounded px-1.5 py-0.5 text-[10px]"
                                      style={{
                                        background:
                                          exportPathMode === mode
                                            ? 'var(--accent-soft)'
                                            : 'var(--bg-elevated)',
                                        color:
                                          exportPathMode === mode
                                            ? 'var(--accent-primary)'
                                            : 'var(--text-muted)',
                                      }}
                                    >
                                      {label}
                                    </button>
                                  ))}
                                </div>
                              </div>
                              <div className="space-y-0.5">
                                {PLAYLIST_EXPORT_FORMATS.map((opt) => (
                                  <button
                                    key={opt.format}
                                    type="button"
                                    onClick={() =>
                                      void handleExport(
                                        pl.name,
                                        opt.format,
                                        exportPathMode,
                                      )
                                    }
                                    className="flex w-full flex-col rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                                  >
                                    <span className="font-medium">
                                      {opt.label}
                                    </span>
                                    <span
                                      className="text-[10px]"
                                      style={{ color: 'var(--text-muted)' }}
                                    >
                                      {opt.description}
                                    </span>
                                  </button>
                                ))}
                              </div>
                            </div>
                          )}
                        </div>

                        {(pl.kind === 'static' || pl.kind === 'folder') && (
                          <button
                            type="button"
                            disabled={deleteMutation.isPending}
                            onClick={() => deleteMutation.mutate(pl.name)}
                            title="删除歌单（不会删除磁盘上的音频文件）"
                            aria-label={`删除 ${pl.name}`}
                            className="rounded border p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-muted)',
                            }}
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                          </button>
                        )}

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
                          <span>播放</span>
                        </button>
                      </div>
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </div>

        {/* 右侧可选展开的歌单曲目明细面板 */}
        {selectedName && (
          <aside
            className="hidden w-[360px] shrink-0 flex-col border-l lg:flex"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div
              className="flex items-center justify-between border-b px-4 py-3"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <div className="min-w-0">
                <div className="truncate text-sm font-semibold">
                  {selectedName}
                </div>
                <div
                  className="font-mono-num text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {selectedDetail ? `${selectedDetail.count} 首` : '加载中…'}
                </div>
              </div>
              <button
                type="button"
                onClick={() => setSelectedName(null)}
                className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                style={{ borderColor: 'var(--border-subtle)' }}
              >
                收起
              </button>
            </div>
            <div className="flex-1 overflow-y-auto">
              {detailLoading ? (
                <div
                  className="py-12 text-center text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  正在加载曲目…
                </div>
              ) : !selectedDetail || selectedDetail.songs.length === 0 ? (
                <div
                  className="py-12 text-center text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  歌单内暂无曲目
                </div>
              ) : (
                selectedDetail.songs.map((song, idx) => (
                  <div
                    key={song.id}
                    className="flex items-center gap-2 border-b px-3 py-2 text-xs last:border-b-0 hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <button
                      type="button"
                      onClick={() => void handlePlayPlaylist(selectedName, idx)}
                      className="min-w-0 flex-1 text-left"
                    >
                      <div className="truncate font-medium">{song.title}</div>
                      <div
                        className="truncate text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {song.artist || '未知艺人'}
                      </div>
                    </button>
                    <FavoriteButton
                      isFavorite={Boolean(song.is_favorite)}
                      label={song.title}
                      onToggle={() =>
                        prefMutation.mutate({
                          songId: song.id,
                          isFavorite: !song.is_favorite,
                        })
                      }
                    />
                    <HalfStarRating
                      value={song.rating ?? 0}
                      ariaLabel={`${song.title} 评分`}
                      onChange={(next) =>
                        prefMutation.mutate({ songId: song.id, rating: next })
                      }
                    />
                    <span
                      className="font-mono-num w-10 shrink-0 text-right text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {formatDuration(song.duration_seconds ?? 0)}
                    </span>
                  </div>
                ))
              )}
            </div>
          </aside>
        )}
      </div>

      <PlaylistImportModal
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onNotify={onNotify}
      />
    </section>
  )
}
