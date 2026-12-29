import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ChevronRight,
  Folder,
  FolderOpen,
  Layers,
  Pin,
  PinOff,
  Play,
  SlidersHorizontal,
  X,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  createApiClient,
  type FolderSongSummary,
  type LibraryFolderItem,
  unwrapApiData,
} from '../../api/client'
import { formatDuration } from '../../lib/format'
import { type PlayableTrack, usePlayerStore } from '../player/playerStore'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from './PreferenceControls'
import type { TagEditTarget } from './TagEditorDrawer'

/** 批量固定一级目录时默认排除的杂项目录名（大小写不敏感）。 */
const DEFAULT_BATCH_EXCLUDED = new Set(['others', 'trashsongs', 'trash'])

interface FoldersViewProps {
  onEditTags: (target: TagEditTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 文件夹歌单视图：按曲库磁盘目录层级浏览、递归/仅当前层播放，并一键固定为动态文件夹歌单。
 *
 * # 参数
 * - `onEditTags`：打开内嵌标签编辑抽屉回调
 * - `onNotify`：轻量提示回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function FoldersView({ onEditTags, onNotify }: FoldersViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)
  const currentTrackId = usePlayerStore(
    (s) => s.tracks[s.currentIndex]?.id ?? null,
  )
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const prefMutation = useSongPreferenceMutation(onNotify)

  const [selectedRootId, setSelectedRootId] = useState<number | undefined>(
    undefined,
  )
  const [currentDir, setCurrentDir] = useState('')
  const [recursive, setRecursive] = useState(true)
  const [batchModalOpen, setBatchModalOpen] = useState(false)
  const [batchSelectedDirs, setBatchSelectedDirs] = useState<Set<string>>(
    () => new Set(),
  )
  const [batchRecursive, setBatchRecursive] = useState(true)

  const { data, isLoading, error } = useQuery({
    queryKey: [
      'library-folders',
      selectedRootId ?? 'default',
      currentDir,
      recursive,
    ],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/folders', {
        params: {
          query: {
            root_id: selectedRootId,
            dir: currentDir || undefined,
            recursive,
          },
        },
      })
      return unwrapApiData(resp)
    },
  })

  const pinMutation = useMutation({
    mutationFn: async (input: {
      rootId: number
      relativeDir: string
      recursive: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/folder', {
        body: {
          root_id: input.rootId,
          relative_dir: input.relativeDir,
          recursive: input.recursive,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (created) => {
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已将文件夹固定为动态歌单「${created.name}」`)
    },
    onError: (err) => {
      onNotify(`固定失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const unpinMutation = useMutation({
    mutationFn: async (playlistName: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/playlists/{name}', {
        params: { path: { name: playlistName } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (removed) => {
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`已取消固定文件夹歌单「${removed.name}」`)
    },
    onError: (err) => {
      onNotify(
        `取消固定失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const batchPinMutation = useMutation({
    mutationFn: async (input: {
      rootId: number
      excludeDirs: string[]
      recursive: boolean
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/folder/batch', {
        body: {
          root_id: input.rootId,
          exclude_dirs: input.excludeDirs,
          recursive: input.recursive,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setBatchModalOpen(false)
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(
        `✓ 已批量固定 ${res.created.length} 个文件夹歌单${res.skipped.length > 0 ? `（跳过 ${res.skipped.length} 个）` : ''}`,
      )
    },
    onError: (err) => {
      onNotify(
        `批量固定失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const breadcrumbs = useMemo(() => {
    if (!currentDir) return []
    const segments = currentDir.split('/').filter(Boolean)
    return segments.map((seg, idx) => ({
      label: seg,
      dir: segments.slice(0, idx + 1).join('/'),
    }))
  }, [currentDir])

  const playableTracks: PlayableTrack[] = useMemo(() => {
    if (!data) return []
    return data.songs.map((song: FolderSongSummary) => ({
      id: song.id,
      title: song.title,
      artist: song.artist || '未知艺人',
      durationSeconds: song.duration_seconds ?? null,
      lyricsSourceKind: song.lyrics_source_kind,
      isFavorite: song.is_favorite,
      rating: song.rating,
    }))
  }, [data])

  const currentFolderLabel = useMemo(() => {
    if (!data) return '文件夹'
    if (!data.current_dir)
      return `文件夹 · ${data.current_root_name || '根目录'}`
    const leaf = data.current_dir.split('/').pop() || data.current_dir
    return `文件夹 · ${leaf}`
  }, [data])

  const handlePlayFolder = (startIndex = 0) => {
    if (playableTracks.length === 0) {
      onNotify('当前文件夹暂无可播放歌曲')
      return
    }
    playFromList(playableTracks, startIndex, currentFolderLabel)
  }

  const openBatchPinDialog = () => {
    if (!data) return
    const initial = new Set<string>()
    for (const sub of data.subfolders) {
      if (
        !sub.pinned_playlist_name &&
        !DEFAULT_BATCH_EXCLUDED.has(sub.name.toLowerCase())
      ) {
        initial.add(sub.name)
      }
    }
    setBatchSelectedDirs(initial)
    setBatchRecursive(true)
    setBatchModalOpen(true)
  }

  const handleTogglePinSubfolder = (folder: LibraryFolderItem) => {
    if (!data?.current_root_id) return
    if (folder.pinned_playlist_name) {
      unpinMutation.mutate(folder.pinned_playlist_name)
    } else {
      pinMutation.mutate({
        rootId: data.current_root_id,
        relativeDir: folder.relative_dir,
        recursive: true,
      })
    }
  }

  const handleTogglePinCurrent = () => {
    if (!data?.current_root_id) return
    if (data.current_pinned_playlist_name) {
      unpinMutation.mutate(data.current_pinned_playlist_name)
    } else {
      pinMutation.mutate({
        rootId: data.current_root_id,
        relativeDir: data.current_dir,
        recursive,
      })
    }
  }

  const roots = data?.roots ?? []
  const activeRootId = data?.current_root_id ?? undefined

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 顶部工具栏：曲库根切换、面包屑、递归开关与快捷操作 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-1.5">
          {roots.length > 1 && (
            <select
              aria-label="选择曲库根目录"
              value={activeRootId ?? ''}
              onChange={(e) => {
                const next = Number(e.target.value)
                setSelectedRootId(Number.isFinite(next) ? next : undefined)
                setCurrentDir('')
              }}
              className="h-8 rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              {roots.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name} ({r.song_count})
                </option>
              ))}
            </select>
          )}

          {/* 面包屑 */}
          <nav
            aria-label="文件夹路径导航"
            className="flex min-w-0 flex-wrap items-center gap-1 text-xs"
          >
            <button
              type="button"
              onClick={() => setCurrentDir('')}
              className="inline-flex items-center gap-1 rounded px-1.5 py-1 hover:bg-[var(--bg-hover)]"
              style={{
                color:
                  currentDir === ''
                    ? 'var(--text-primary)'
                    : 'var(--text-secondary)',
                fontWeight: currentDir === '' ? 600 : 400,
              }}
            >
              <FolderOpen
                className="h-3.5 w-3.5 shrink-0"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>{data?.current_root_name || '曲库根目录'}</span>
            </button>
            {breadcrumbs.map((crumb, idx) => {
              const isLast = idx === breadcrumbs.length - 1
              return (
                <span
                  key={crumb.dir}
                  className="inline-flex items-center gap-1"
                >
                  <ChevronRight
                    className="h-3.5 w-3.5"
                    style={{ color: 'var(--text-muted)' }}
                  />
                  <button
                    type="button"
                    onClick={() => setCurrentDir(crumb.dir)}
                    className="rounded px-1.5 py-1 hover:bg-[var(--bg-hover)]"
                    style={{
                      color: isLast
                        ? 'var(--text-primary)'
                        : 'var(--text-secondary)',
                      fontWeight: isLast ? 600 : 400,
                    }}
                  >
                    {crumb.label}
                  </button>
                </span>
              )
            })}
          </nav>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => setRecursive((prev) => !prev)}
            title="切换是否递归包含子目录内的歌曲"
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
            style={{
              background: recursive
                ? 'var(--accent-soft)'
                : 'var(--bg-surface)',
              borderColor: recursive
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
              color: recursive
                ? 'var(--accent-primary)'
                : 'var(--text-secondary)',
            }}
          >
            <Layers className="h-3.5 w-3.5" />
            <span>{recursive ? '含子目录' : '仅当前层'}</span>
          </button>

          {activeRootId != null &&
            currentDir === '' &&
            (data?.subfolders.length ?? 0) > 0 && (
              <button
                type="button"
                onClick={openBatchPinDialog}
                className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Pin className="h-3.5 w-3.5" />
                <span>一键固定一级目录</span>
              </button>
            )}

          {activeRootId != null && currentDir !== '' && (
            <button
              type="button"
              disabled={pinMutation.isPending || unpinMutation.isPending}
              onClick={handleTogglePinCurrent}
              className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                background: data?.current_pinned_playlist_name
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                borderColor: data?.current_pinned_playlist_name
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: data?.current_pinned_playlist_name
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              {data?.current_pinned_playlist_name ? (
                <>
                  <PinOff className="h-3.5 w-3.5" />
                  <span>已固定为歌单</span>
                </>
              ) : (
                <>
                  <Pin className="h-3.5 w-3.5" />
                  <span>固定为文件夹歌单</span>
                </>
              )}
            </button>
          )}

          <button
            type="button"
            disabled={playableTracks.length === 0}
            onClick={() => handlePlayFolder(0)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            <span>播放全部 ({playableTracks.length})</span>
          </button>
        </div>
      </div>

      {/* 主体内容区：子文件夹网格 + 当前目录歌曲列表 */}
      <div className="flex-1 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在读取曲库目录结构…
          </div>
        ) : error ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: '#e5486d' }}
          >
            加载文件夹失败：
            {error instanceof Error ? error.message : String(error)}
          </div>
        ) : !data?.current_root_id ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            尚未配置曲库根目录，请先前往「设置」添加并扫描曲库目录。
          </div>
        ) : (
          <div className="space-y-6">
            {/* 子文件夹网格 */}
            {data.subfolders.length > 0 && (
              <div>
                <div className="mb-2.5 flex items-center justify-between">
                  <h2
                    className="text-xs font-semibold"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    子文件夹（{data.subfolders.length}）
                  </h2>
                </div>
                <div className="grid grid-cols-[repeat(auto-fill,minmax(220px,1fr))] gap-3">
                  {data.subfolders.map((folder) => {
                    const pinned = Boolean(folder.pinned_playlist_name)
                    return (
                      <div
                        key={folder.relative_dir}
                        className="group flex items-center justify-between gap-2 rounded-[10px] border p-3 transition hover:border-[var(--border-strong)]"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: pinned
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                        }}
                      >
                        <button
                          type="button"
                          onClick={() => setCurrentDir(folder.relative_dir)}
                          className="flex min-w-0 flex-1 items-center gap-2.5 text-left"
                        >
                          <div
                            className="flex h-9 w-9 shrink-0 items-center justify-center rounded-lg"
                            style={{
                              background: pinned
                                ? 'var(--accent-soft)'
                                : 'var(--bg-elevated)',
                              color: pinned
                                ? 'var(--accent-primary)'
                                : 'var(--text-secondary)',
                            }}
                          >
                            <Folder className="h-4 w-4" />
                          </div>
                          <div className="min-w-0 flex-1">
                            <div className="truncate text-[13px] font-medium">
                              {folder.name}
                            </div>
                            <div
                              className="font-mono-num mt-0.5 text-[11px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {folder.song_count} 首{pinned ? ' · 已固定' : ''}
                            </div>
                          </div>
                        </button>

                        <button
                          type="button"
                          disabled={
                            pinMutation.isPending || unpinMutation.isPending
                          }
                          onClick={() => handleTogglePinSubfolder(folder)}
                          title={
                            pinned
                              ? `取消固定歌单「${folder.pinned_playlist_name}」`
                              : `固定「${folder.name}」为动态文件夹歌单`
                          }
                          aria-label={
                            pinned
                              ? `取消固定 ${folder.name}`
                              : `固定 ${folder.name} 为歌单`
                          }
                          className="melo-pressable shrink-0 rounded-md p-1.5 hover:bg-[var(--bg-hover)] disabled:opacity-50"
                          style={{
                            color: pinned
                              ? 'var(--accent-primary)'
                              : 'var(--text-muted)',
                          }}
                        >
                          {pinned ? (
                            <PinOff className="h-3.5 w-3.5" />
                          ) : (
                            <Pin className="h-3.5 w-3.5" />
                          )}
                        </button>
                      </div>
                    )
                  })}
                </div>
              </div>
            )}

            {/* 当前目录歌曲列表 */}
            <div>
              <div className="mb-2 flex items-center justify-between">
                <h2
                  className="text-xs font-semibold"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  曲目（{data.songs.length} 首
                  {recursive ? ' · 含子目录' : ' · 仅当前层'}）
                </h2>
              </div>

              {data.songs.length === 0 ? (
                <div
                  className="rounded-lg border py-10 text-center text-xs"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  {recursive
                    ? '该目录下暂无已索引歌曲'
                    : '当前层没有直接存放的音频文件，可开启「含子目录」查看嵌套曲目'}
                </div>
              ) : (
                <div
                  className="overflow-hidden rounded-[10px] border"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    background: 'var(--bg-surface)',
                  }}
                >
                  {data.songs.map((song, idx) => {
                    const active = currentTrackId === song.id
                    return (
                      <div
                        key={song.id}
                        className="flex items-center gap-3 border-b px-3 py-2 text-xs last:border-b-0 hover:bg-[var(--bg-hover)]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          background: active ? 'var(--accent-soft)' : undefined,
                        }}
                      >
                        <button
                          type="button"
                          onClick={() => handlePlayFolder(idx)}
                          aria-label={`播放 ${song.title}`}
                          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md hover:bg-[var(--bg-elevated)]"
                          style={{
                            color: active
                              ? 'var(--accent-primary)'
                              : 'var(--text-muted)',
                          }}
                        >
                          {active && isPlaying ? (
                            <span className="font-mono-num text-[11px] font-bold">
                              ▶
                            </span>
                          ) : (
                            <Play className="h-3.5 w-3.5" />
                          )}
                        </button>

                        <button
                          type="button"
                          onClick={() => handlePlayFolder(idx)}
                          className="min-w-0 flex-1 text-left"
                        >
                          <div
                            className="truncate font-medium"
                            style={{
                              color: active
                                ? 'var(--accent-primary)'
                                : 'var(--text-primary)',
                            }}
                          >
                            {song.title}
                          </div>
                          <div
                            className="mt-0.5 flex items-center gap-2 truncate text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            <span className="truncate">
                              {song.artist || '未知艺人'}
                            </span>
                            <span className="opacity-50">·</span>
                            <span className="truncate opacity-80">
                              {song.relative_path}
                            </span>
                          </div>
                        </button>

                        <div className="hidden items-center gap-1.5 sm:flex">
                          <FavoriteButton
                            isFavorite={song.is_favorite}
                            label={song.title}
                            onToggle={() =>
                              prefMutation.mutate({
                                songId: song.id,
                                isFavorite: !song.is_favorite,
                              })
                            }
                          />
                          <HalfStarRating
                            value={song.rating}
                            ariaLabel={`${song.title} 评分`}
                            onChange={(next) =>
                              prefMutation.mutate({
                                songId: song.id,
                                rating: next,
                              })
                            }
                          />
                        </div>

                        <span
                          className="font-mono-num w-11 shrink-0 text-right text-[11px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {formatDuration(song.duration_seconds ?? 0)}
                        </span>

                        <button
                          type="button"
                          onClick={() =>
                            onEditTags({
                              id: song.id,
                              title: song.title,
                              artist: song.artist ?? '',
                            })
                          }
                          title="编辑音频内嵌标签"
                          aria-label={`编辑 ${song.title} 内嵌标签`}
                          className="rounded p-1 hover:bg-[var(--bg-elevated)]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          <SlidersHorizontal className="h-3.5 w-3.5" />
                        </button>
                      </div>
                    )
                  })}
                </div>
              )}
            </div>
          </div>
        )}
      </div>

      {/* 一键批量固定一级子目录弹窗 */}
      {batchModalOpen && data?.current_root_id != null && (
        <div className="fixed inset-0 z-[65] flex items-center justify-center p-4">
          <button
            type="button"
            aria-label="关闭批量固定弹窗"
            onClick={() => setBatchModalOpen(false)}
            className="fixed inset-0 bg-black/40 backdrop-blur-xs"
          />
          <div
            role="dialog"
            aria-label="批量固定一级目录为文件夹歌单"
            className="relative z-10 flex max-h-[82vh] w-[480px] max-w-full flex-col overflow-hidden rounded-[14px] border"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
              boxShadow: 'var(--shadow-overlay)',
            }}
          >
            <div
              className="flex items-center justify-between border-b px-4 py-3"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <div>
                <h3 className="text-sm font-semibold">
                  一键固定一级目录为文件夹歌单
                </h3>
                <p
                  className="mt-0.5 text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  动态跟随目录内增删歌曲，已默认取消勾选 Others / TrashSongs
                </p>
              </div>
              <button
                type="button"
                onClick={() => setBatchModalOpen(false)}
                aria-label="关闭"
                className="rounded p-1 hover:bg-[var(--bg-hover)]"
              >
                <X className="h-4 w-4" />
              </button>
            </div>

            <div className="flex-1 space-y-2 overflow-y-auto p-4">
              <label
                className="mb-2 flex cursor-pointer items-center justify-between rounded-lg border px-3 py-2 text-xs"
                style={{
                  borderColor: 'var(--border-subtle)',
                  background: 'var(--bg-elevated)',
                }}
              >
                <span>默认递归包含嵌套子目录（可随时在单歌单上切换）</span>
                <input
                  type="checkbox"
                  checked={batchRecursive}
                  onChange={(e) => setBatchRecursive(e.target.checked)}
                />
              </label>

              {data.subfolders.map((sub) => {
                const alreadyPinned = Boolean(sub.pinned_playlist_name)
                const checked = batchSelectedDirs.has(sub.name)
                return (
                  <label
                    key={sub.relative_dir}
                    className={`flex items-center justify-between rounded-lg border px-3 py-2 text-xs ${
                      alreadyPinned
                        ? 'opacity-55'
                        : 'cursor-pointer hover:bg-[var(--bg-hover)]'
                    }`}
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <span className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        disabled={alreadyPinned}
                        checked={alreadyPinned || checked}
                        onChange={() => {
                          setBatchSelectedDirs((prev) => {
                            const next = new Set(prev)
                            if (next.has(sub.name)) next.delete(sub.name)
                            else next.add(sub.name)
                            return next
                          })
                        }}
                      />
                      <span className="font-medium">{sub.name}</span>
                    </span>
                    <span
                      className="font-mono-num text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {sub.song_count} 首{alreadyPinned ? ' · 已固定' : ''}
                    </span>
                  </label>
                )
              })}
            </div>

            <div
              className="flex items-center justify-between border-t px-4 py-3"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <span className="text-xs" style={{ color: 'var(--text-muted)' }}>
                已选 {batchSelectedDirs.size} 个目录
              </span>
              <div className="flex items-center gap-2">
                <button
                  type="button"
                  onClick={() => setBatchModalOpen(false)}
                  className="rounded-md border px-3 py-1.5 text-xs hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  取消
                </button>
                <button
                  type="button"
                  disabled={
                    batchSelectedDirs.size === 0 || batchPinMutation.isPending
                  }
                  onClick={() => {
                    const excludeDirs = data.subfolders
                      .filter(
                        (s) =>
                          !s.pinned_playlist_name &&
                          !batchSelectedDirs.has(s.name),
                      )
                      .map((s) => s.name)
                    batchPinMutation.mutate({
                      rootId: data.current_root_id as number,
                      excludeDirs,
                      recursive: batchRecursive,
                    })
                  }}
                  className="rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                  style={{
                    background: 'var(--accent-primary)',
                    color: '#fff',
                  }}
                >
                  {batchPinMutation.isPending
                    ? '固定中…'
                    : `确认固定 (${batchSelectedDirs.size})`}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}
    </section>
  )
}
