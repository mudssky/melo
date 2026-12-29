import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ChevronRight,
  Folder,
  FolderOpen,
  Layers,
  Pin,
  PinOff,
  Play,
  X,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  createApiClient,
  type LibraryFolderItem,
  unwrapApiData,
} from '../../api/client'
import { usePlayerStore } from '../player/playerStore'
import type { TagEditTarget } from './TagEditorDrawer'
import { TrackSortBar, TrackTable, trackRowToPlayable } from './TrackTable'
import { sortTrackItems, useViewSortPreference } from './useViewSortPreference'

/** 批量固定一级目录时默认排除的杂项目录名（大小写不敏感）。 */
const DEFAULT_BATCH_EXCLUDED = new Set(['others', 'trashsongs', 'trash'])

interface FoldersViewProps {
  onEditTags: (target: TagEditTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 文件夹歌单视图：按曲库磁盘目录层级浏览、递归/仅当前层播放，并接入统一可排序虚拟滚动 `TrackTable` 与后端排序记忆。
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

  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference('folders', 'added_at', 'desc')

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

  const sortedSongs = useMemo(() => {
    if (!data?.songs) return []
    return sortTrackItems(data.songs, sortBy, sortOrder)
  }, [data?.songs, sortBy, sortOrder])

  const currentFolderLabel = useMemo(() => {
    if (!data) return '文件夹'
    if (!data.current_dir)
      return `文件夹 · ${data.current_root_name || '根目录'}`
    const leaf = data.current_dir.split('/').pop() || data.current_dir
    return `文件夹 · ${leaf}`
  }, [data])

  const handlePlayFolder = (startIndex = 0) => {
    if (sortedSongs.length === 0) {
      onNotify('当前文件夹暂无可播放歌曲')
      return
    }
    playFromList(
      sortedSongs.map(trackRowToPlayable),
      startIndex,
      currentFolderLabel,
    )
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
      {/* 顶部工具栏：曲库根切换、面包屑、递归开关、排序选择器与快捷操作 */}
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
          <TrackSortBar
            sortBy={sortBy}
            sortOrder={sortOrder}
            onChangeSort={setSort}
            onToggleOrder={toggleOrder}
          />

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
            disabled={sortedSongs.length === 0}
            onClick={() => handlePlayFolder(0)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            <span>播放全部 ({sortedSongs.length})</span>
          </button>
        </div>
      </div>

      {/* 子文件夹网格区（有子文件夹时限高滚动画廊，下方给虚拟滚动表格留足空间） */}
      {!isLoading && !error && data && data.subfolders.length > 0 && (
        <div
          className="max-h-[34%] shrink-0 overflow-y-auto border-b px-4 py-3"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
          }}
        >
          <div className="mb-2 flex items-center justify-between">
            <h2
              className="text-[11px] font-semibold"
              style={{ color: 'var(--text-muted)' }}
            >
              子文件夹（{data.subfolders.length}）
            </h2>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(210px,1fr))] gap-2.5">
            {data.subfolders.map((folder) => {
              const pinned = Boolean(folder.pinned_playlist_name)
              return (
                <div
                  key={folder.relative_dir}
                  className="group flex items-center justify-between gap-2 rounded-[10px] border p-2.5 transition hover:border-[var(--border-strong)]"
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
                      className="flex h-8 w-8 shrink-0 items-center justify-center rounded-lg"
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
                    disabled={pinMutation.isPending || unpinMutation.isPending}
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

      {/* 统一可排序虚拟滚动曲目表格 */}
      <TrackTable
        songs={sortedSongs}
        sortBy={sortBy}
        sortOrder={sortOrder}
        onToggleColumnSort={toggleColumnSort}
        onPlayRow={handlePlayFolder}
        onEditTags={onEditTags}
        onNotify={onNotify}
        showRelativePath
        isLoading={isLoading}
        loadingText="正在读取曲库目录结构…"
        errorText={
          error
            ? `加载文件夹失败：${error instanceof Error ? error.message : String(error)}`
            : null
        }
        emptyText={
          !data?.current_root_id
            ? '尚未配置曲库根目录，请先前往「设置」添加并扫描曲库目录。'
            : recursive
              ? '该目录下暂无已索引歌曲'
              : '当前层没有直接存放的音频文件，可开启「含子目录」查看嵌套曲目'
        }
      />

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
