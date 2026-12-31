import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ArrowLeft,
  ChevronRight,
  Copy,
  Download,
  Folder,
  FolderOpen,
  ImagePlus,
  Layers,
  ListMusic,
  Pin,
  PinOff,
  Play,
  Sparkles,
  Trash2,
  X,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  buildPlaylistCoverUrl,
  createApiClient,
  downloadPlaylistExport,
  type ExportPathMode,
  PLAYLIST_EXPORT_FORMATS,
  type PlaylistFileFormat,
  unwrapApiData,
} from '../../api/client'
import { getErrorMessage, readImageFileAsDataUrl } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import { ContextStatsStrip } from '../stats/ContextStatsStrip'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import type { TagEditTarget } from './TagEditorDrawer'
import {
  TrackGroupBar,
  TrackSortBar,
  TrackTable,
  type TrackTableRow,
  trackRowToPlayable,
} from './TrackTable'
import {
  buildGroupedTrackRows,
  loadTrackGroupMode,
  saveTrackGroupMode,
  type TrackGroupMode,
} from './trackGrouping'
import { sortTrackItems, useViewSortPreference } from './useViewSortPreference'

/** 歌单全宽详情页的目标来源：已持久化歌单（静态/智能/已固定）或直接打开的曲库文件夹歌单。 */
export type PlaylistTarget =
  | { type: 'stored'; name: string }
  | { type: 'folder'; rootId: number; relativeDir: string; label?: string }

interface PlaylistDetailViewProps {
  target: PlaylistTarget
  onSelectTarget: (next: PlaylistTarget | null) => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 全宽歌单详情页：统一承接「静态歌单 / 智能歌单 / 已固定文件夹歌单」与「直开曲库文件夹歌单」，
 * 复用 `TrackTable`（粘性可点击排序表头 + 加入时间 + 虚拟滚动 + 后端排序记忆）。
 *
 * # 参数
 * - `target`：当前展示的歌单或文件夹目标
 * - `onSelectTarget`：切换子目录或返回「我的歌单」总览的回调
 * - `onEditTags`：打开「编辑歌曲信息」抽屉回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlaylistDetailView({
  target,
  onSelectTarget,
  onEditTags,
  onInspectSong,
  onNotify,
}: PlaylistDetailViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)

  const [folderRecursive, setFolderRecursive] = useState(true)
  const [exportOpen, setExportOpen] = useState(false)
  const [exportPathMode, setExportPathMode] =
    useState<ExportPathMode>('relative')

  const isStored = target.type === 'stored'
  const viewKey = isStored
    ? `playlist:${target.name}`
    : `folder:${target.rootId}:${target.relativeDir}`
  const defaultSortBy = isStored ? 'default' : 'added_at'
  const defaultSortOrder = isStored ? 'asc' : 'desc'

  const { sortBy, sortOrder, setSort, toggleOrder, toggleColumnSort } =
    useViewSortPreference(viewKey, defaultSortBy, defaultSortOrder)

  const [groupMode, setGroupMode] = useState<TrackGroupMode>(() =>
    loadTrackGroupMode(viewKey),
  )
  const [collapsedGroups, setCollapsedGroups] = useState<Set<string>>(
    () => new Set(),
  )

  useEffect(() => {
    setGroupMode(loadTrackGroupMode(viewKey))
    setCollapsedGroups(new Set())
  }, [viewKey])

  const handleChangeGroupMode = useCallback(
    (next: TrackGroupMode) => {
      setGroupMode(next)
      setCollapsedGroups(new Set())
      saveTrackGroupMode(viewKey, next)
    },
    [viewKey],
  )

  const handleToggleGroupCollapse = useCallback((groupKey: string) => {
    setCollapsedGroups((prev) => {
      const next = new Set(prev)
      if (next.has(groupKey)) next.delete(groupKey)
      else next.add(groupKey)
      return next
    })
  }, [])

  const {
    data: storedDetail,
    isLoading: storedLoading,
    error: storedError,
  } = useQuery({
    queryKey: ['playlist-detail', isStored ? target.name : null],
    enabled: isStored,
    queryFn: async () => {
      if (target.type !== 'stored') return null
      const api = createApiClient()
      const resp = await api.GET('/api/playlists/{name}', {
        params: { path: { name: target.name } },
      })
      return unwrapApiData(resp)
    },
  })

  const {
    data: folderDetail,
    isLoading: folderLoading,
    error: folderError,
  } = useQuery({
    queryKey: [
      'library-folders',
      !isStored ? target.rootId : null,
      !isStored ? target.relativeDir : null,
      folderRecursive,
    ],
    enabled: !isStored,
    queryFn: async () => {
      if (target.type !== 'folder') return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/folders', {
        params: {
          query: {
            root_id: target.rootId,
            dir: target.relativeDir || undefined,
            recursive: folderRecursive,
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
      void queryClient.invalidateQueries({
        queryKey: ['library-folders-overview'],
      })
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已固定歌单：${created.name}`)
    },
    onError: (err) => {
      onNotify(`置顶失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const unpinOrDeleteMutation = useMutation({
    mutationFn: async (name: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/playlists/{name}', {
        params: { path: { name } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (removed) => {
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      void queryClient.invalidateQueries({
        queryKey: ['library-folders-overview'],
      })
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`已移除歌单「${removed.name}」`)
      if (target.type === 'stored') {
        onSelectTarget(null)
      }
    },
    onError: (err) => {
      onNotify(`操作失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const toggleStoredRecursiveMutation = useMutation({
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
        `✓ 已切换为${res.folder_spec.recursive ? '递归包含子目录' : '仅当前层'}`,
      )
    },
    onError: (err) => {
      onNotify(`切换失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const batchScrapeMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const body =
        target.type === 'stored'
          ? { playlist_name: target.name }
          : { song_ids: sortedSongs.map((s) => s.id) }
      const resp = await api.POST('/api/scrape/batch-run', { body })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['jobloom-summary'] })
      if (!res.run_id || res.total_items === 0) {
        onNotify(
          `该歌单暂无需要补全的曲目（已完整 ${res.skipped_complete} 首，人工锁定 ${res.skipped_locked} 首）`,
        )
        return
      }
      onNotify(
        `✓ 已提交后台批量刮削批次（共 ${res.total_items} 首，跳过完整 ${res.skipped_complete} / 锁定 ${res.skipped_locked}），可在「设置 → 任务中心」查看进度`,
      )
    },
    onError: (err) => {
      onNotify(
        `提交批量刮削失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const snapshotMutation = useMutation({
    mutationFn: async (input: {
      sourceName?: string
      customName: string
      songIds: number[]
    }) => {
      const api = createApiClient()
      if (input.sourceName) {
        const resp = await api.POST('/api/playlists/{name}/snapshot', {
          params: { path: { name: input.sourceName } },
          body: {},
        })
        return unwrapApiData(resp)
      }
      const resp = await api.POST('/api/playlists/import', {
        body: {
          name: input.customName,
          description: `由曲库文件夹保存的静态歌单`,
          song_ids: input.songIds,
          conflict_strategy: 'rename',
        },
      })
      const created = unwrapApiData(resp)
      return { name: created.name, count: created.imported_count }
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已另存为可编辑静态歌单「${res.name}」（${res.count} 首）`)
    },
    onError: (err) => {
      onNotify(
        `另存静态歌单失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const rawSongs = useMemo(() => {
    if (isStored) return storedDetail?.songs ?? []
    return folderDetail?.songs ?? []
  }, [isStored, storedDetail?.songs, folderDetail?.songs])

  const sortedSongs = useMemo(
    () => sortTrackItems(rawSongs, sortBy, sortOrder),
    [rawSongs, sortBy, sortOrder],
  )

  const groupedPreview = useMemo(
    () => buildGroupedTrackRows(sortedSongs, groupMode, collapsedGroups),
    [sortedSongs, groupMode, collapsedGroups],
  )

  const allCollapsed =
    groupedPreview.groups.length > 0 &&
    groupedPreview.groups.every((g) => collapsedGroups.has(g.key))

  const handleToggleCollapseAll = useCallback(() => {
    if (allCollapsed) {
      setCollapsedGroups(new Set())
    } else {
      setCollapsedGroups(new Set(groupedPreview.groups.map((g) => g.key)))
    }
  }, [allCollapsed, groupedPreview.groups])

  const displayTitle = useMemo(() => {
    if (target.type === 'stored') return target.name
    if (target.label) return target.label
    if (!target.relativeDir) {
      return folderDetail?.current_root_name || '曲库根目录'
    }
    return target.relativeDir.split('/').pop() || target.relativeDir
  }, [target, folderDetail?.current_root_name])

  const breadcrumbs = useMemo(() => {
    if (target.type !== 'folder' || !target.relativeDir) return []
    const segs = target.relativeDir.split('/').filter(Boolean)
    return segs.map((seg, idx) => ({
      label: seg,
      dir: segs.slice(0, idx + 1).join('/'),
    }))
  }, [target])

  const handlePlayAll = (startIndex = 0) => {
    const sourceSongs =
      groupMode === 'flat' ? sortedSongs : groupedPreview.orderedSongs
    if (sourceSongs.length === 0) {
      onNotify(`「${displayTitle}」当前暂无歌曲`)
      return
    }
    playFromList(
      sourceSongs.map(trackRowToPlayable),
      startIndex,
      `歌单 · ${displayTitle}`,
      {
        kind: target.type === 'stored' ? 'playlist' : 'folder',
        key: viewKey,
      },
    )
  }

  const handlePlayGroupedTrack = useCallback(
    (orderedSongs: TrackTableRow[], orderedIndex: number) => {
      if (orderedSongs.length === 0) return
      playFromList(
        orderedSongs.map(trackRowToPlayable),
        orderedIndex,
        `歌单 · ${displayTitle}`,
        {
          kind: target.type === 'stored' ? 'playlist' : 'folder',
          key: viewKey,
        },
      )
    },
    [displayTitle, playFromList, target.type, viewKey],
  )

  const handlePlayGroup = useCallback(
    (groupSongs: TrackTableRow[], groupLabel: string) => {
      if (groupSongs.length === 0) return
      playFromList(
        groupSongs.map(trackRowToPlayable),
        0,
        `${displayTitle} · ${groupLabel}`,
        {
          kind: target.type === 'stored' ? 'playlist' : 'folder',
          key: viewKey,
        },
      )
      onNotify(`开始播放分组「${groupLabel}」（${groupSongs.length} 首）`)
    },
    [displayTitle, onNotify, playFromList, target.type, viewKey],
  )

  const handleExport = async (
    name: string,
    format: PlaylistFileFormat,
    pathMode: ExportPathMode,
  ) => {
    setExportOpen(false)
    try {
      const saved = await downloadPlaylistExport(name, format, pathMode)
      onNotify(`✓ 已导出 ${saved}`)
    } catch (err) {
      onNotify(`导出失败：${err instanceof Error ? err.message : String(err)}`)
    }
  }

  const coverFileInputRef = useRef<HTMLInputElement | null>(null)
  const uploadCoverMutation = useMutation({
    mutationFn: async (input: { name: string; coverBase64: string }) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/playlists/{name}/cover', {
        params: { path: { name: input.name } },
        body: { cover_base64: input.coverBase64 },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({
        queryKey: ['playlist-detail', res.name],
      })
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      onNotify(`✓ 已更新歌单「${res.name}」自定义封面`)
    },
    onError: (err) => {
      onNotify(
        `更新封面失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const removeCoverMutation = useMutation({
    mutationFn: async (name: string) => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/playlists/{name}/cover', {
        params: { path: { name } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({
        queryKey: ['playlist-detail', res.name],
      })
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      onNotify(`已移除歌单「${res.name}」自定义封面`)
    },
    onError: (err) => {
      onNotify(
        `移除封面失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const handleCoverFileChange = (file: File | undefined) => {
    if (!file || target.type !== 'stored') return
    void readImageFileAsDataUrl(file)
      .then((coverBase64) => {
        uploadCoverMutation.mutate({ name: target.name, coverBase64 })
      })
      .catch((err) => onNotify(getErrorMessage(err)))
  }

  const isLoading = isStored ? storedLoading : folderLoading
  const errorObj = isStored ? storedError : folderError
  const isFolderKind =
    target.type === 'folder' || storedDetail?.kind === 'folder'
  const pinnedName =
    target.type === 'folder'
      ? (folderDetail?.current_pinned_playlist_name ?? null)
      : null
  const exportablePlaylistName =
    target.type === 'stored' ? target.name : pinnedName

  return (
    <section className="melo-view-enter flex flex-1 flex-col overflow-hidden">
      {/* 顶部歌单信息与操作栏 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <button
            type="button"
            onClick={() => onSelectTarget(null)}
            className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <ArrowLeft className="h-3.5 w-3.5" />
            <span>全部歌单</span>
          </button>

          <div className="flex min-w-0 items-center gap-2">
            {target.type === 'stored' && storedDetail?.kind !== 'smart' && (
              <>
                <input
                  ref={coverFileInputRef}
                  type="file"
                  accept="image/jpeg,image/png,image/webp"
                  className="hidden"
                  onChange={(e) => {
                    handleCoverFileChange(e.target.files?.[0])
                    e.currentTarget.value = ''
                  }}
                />
                <div className="group relative flex h-9 w-9 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-elevated)]">
                  {storedDetail?.cover_blob_sha256 ? (
                    <img
                      src={buildPlaylistCoverUrl(
                        target.name,
                        storedDetail.cover_blob_sha256,
                      )}
                      alt={displayTitle}
                      className="h-full w-full object-cover"
                    />
                  ) : isFolderKind ? (
                    <FolderOpen
                      className="h-4 w-4"
                      style={{ color: 'var(--accent-primary)' }}
                    />
                  ) : (
                    <ListMusic
                      className="h-4 w-4"
                      style={{ color: 'var(--accent-primary)' }}
                    />
                  )}
                  <button
                    type="button"
                    onClick={() => coverFileInputRef.current?.click()}
                    title="上传或更换歌单自定义封面"
                    aria-label="上传或更换歌单自定义封面"
                    className="absolute inset-0 flex items-center justify-center bg-black/50 text-white opacity-0 transition group-hover:opacity-100"
                  >
                    <ImagePlus className="h-3.5 w-3.5" />
                  </button>
                </div>
                {storedDetail?.cover_blob_sha256 && (
                  <button
                    type="button"
                    disabled={removeCoverMutation.isPending}
                    onClick={() => removeCoverMutation.mutate(target.name)}
                    title="移除歌单自定义封面"
                    aria-label="移除歌单自定义封面"
                    className="inline-flex h-6 w-6 shrink-0 items-center justify-center rounded border hover:bg-[var(--bg-hover)] hover:text-red-500"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    <X className="h-3 w-3" />
                  </button>
                )}
              </>
            )}
            {(target.type !== 'stored' || storedDetail?.kind === 'smart') &&
              (isFolderKind ? (
                <FolderOpen
                  className="h-4 w-4 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
              ) : storedDetail?.kind === 'smart' ? (
                <Sparkles
                  className="h-4 w-4 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
              ) : (
                <ListMusic
                  className="h-4 w-4 shrink-0"
                  style={{ color: 'var(--accent-primary)' }}
                />
              ))}
            <h2 className="truncate text-sm font-semibold">{displayTitle}</h2>
            <span
              className="rounded px-1.5 py-0.5 text-[10px] font-medium"
              style={{
                background: isFolderKind
                  ? 'var(--accent-soft)'
                  : 'var(--bg-elevated)',
                color: isFolderKind
                  ? 'var(--accent-primary)'
                  : 'var(--text-muted)',
              }}
            >
              {isFolderKind
                ? '文件夹歌单'
                : storedDetail?.kind === 'smart'
                  ? '智能歌单'
                  : '静态歌单'}
            </span>
            <span
              className="font-mono-num text-xs"
              style={{ color: 'var(--text-muted)' }}
            >
              {sortedSongs.length} 首
            </span>
          </div>

          {breadcrumbs.length > 1 && target.type === 'folder' && (
            <nav
              aria-label="文件夹层级"
              className="hidden items-center gap-1 text-xs md:flex"
            >
              {breadcrumbs.map((crumb, idx) => (
                <span
                  key={crumb.dir}
                  className="inline-flex items-center gap-1"
                >
                  {idx > 0 && (
                    <ChevronRight
                      className="h-3 w-3"
                      style={{ color: 'var(--text-muted)' }}
                    />
                  )}
                  <button
                    type="button"
                    onClick={() =>
                      onSelectTarget({
                        type: 'folder',
                        rootId: target.rootId,
                        relativeDir: crumb.dir,
                        label: crumb.label,
                      })
                    }
                    className="rounded px-1 py-0.5 hover:bg-[var(--bg-hover)]"
                    style={{
                      color:
                        idx === breadcrumbs.length - 1
                          ? 'var(--text-primary)'
                          : 'var(--text-muted)',
                    }}
                  >
                    {crumb.label}
                  </button>
                </span>
              ))}
            </nav>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <TrackGroupBar
            groupMode={groupMode}
            onChangeGroupMode={handleChangeGroupMode}
            groupCount={groupedPreview.groups.length}
            allCollapsed={allCollapsed}
            onToggleCollapseAll={handleToggleCollapseAll}
          />
          <TrackSortBar
            sortBy={sortBy}
            sortOrder={sortOrder}
            onChangeSort={setSort}
            onToggleOrder={toggleOrder}
          />

          {/* 文件夹递归开关 */}
          {target.type === 'folder' && (
            <button
              type="button"
              onClick={() => setFolderRecursive((prev) => !prev)}
              title="切换是否递归包含子目录歌曲"
              className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                background: folderRecursive
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                borderColor: folderRecursive
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: folderRecursive
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              <Layers className="h-3.5 w-3.5" />
              <span>{folderRecursive ? '含子目录' : '仅当前层'}</span>
            </button>
          )}

          {target.type === 'stored' &&
            storedDetail?.kind === 'folder' &&
            storedDetail.folder_spec && (
              <button
                type="button"
                disabled={toggleStoredRecursiveMutation.isPending}
                onClick={() =>
                  toggleStoredRecursiveMutation.mutate({
                    name: target.name,
                    recursive: !storedDetail.folder_spec?.recursive,
                  })
                }
                className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
                style={{
                  background: storedDetail.folder_spec.recursive
                    ? 'var(--accent-soft)'
                    : 'var(--bg-surface)',
                  borderColor: storedDetail.folder_spec.recursive
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: storedDetail.folder_spec.recursive
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                <Layers className="h-3.5 w-3.5" />
                <span>
                  {storedDetail.folder_spec.recursive ? '含子目录' : '仅当前层'}
                </span>
              </button>
            )}

          {/* 置顶 / 取消置顶文件夹到我的歌单 */}
          {target.type === 'folder' && (
            <button
              type="button"
              disabled={
                pinMutation.isPending || unpinOrDeleteMutation.isPending
              }
              onClick={() => {
                if (pinnedName) {
                  unpinOrDeleteMutation.mutate(pinnedName)
                } else {
                  pinMutation.mutate({
                    rootId: target.rootId,
                    relativeDir: target.relativeDir,
                    recursive: folderRecursive,
                  })
                }
              }}
              className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                background: pinnedName
                  ? 'var(--accent-soft)'
                  : 'var(--bg-surface)',
                borderColor: pinnedName
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                color: pinnedName
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              {pinnedName ? (
                <>
                  <PinOff className="h-3.5 w-3.5" />
                  <span>已置顶</span>
                </>
              ) : (
                <>
                  <Pin className="h-3.5 w-3.5" />
                  <span>置顶歌单</span>
                </>
              )}
            </button>
          )}

          {/* 另存为静态歌单快照 */}
          {(isFolderKind || storedDetail?.kind === 'smart') && (
            <button
              type="button"
              disabled={snapshotMutation.isPending || sortedSongs.length === 0}
              onClick={() =>
                snapshotMutation.mutate({
                  sourceName:
                    target.type === 'stored' ? target.name : undefined,
                  customName: `${displayTitle} (静态)`,
                  songIds: sortedSongs.map((s) => s.id),
                })
              }
              title="另存为可自由增删重排的静态歌单"
              className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <Copy className="h-3.5 w-3.5" />
              <span>另存静态</span>
            </button>
          )}

          {/* 一键提交 JobLoom 批量刮削批次 */}
          <button
            type="button"
            disabled={batchScrapeMutation.isPending || sortedSongs.length === 0}
            onClick={() => batchScrapeMutation.mutate()}
            title="提交 JobLoom 后台批次，为当前歌单缺失封面/歌词/标签的曲目按高置信度自动补全（低置信度进待复核）"
            className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)] disabled:opacity-50"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <Sparkles className="h-3.5 w-3.5" />
            <span>
              {batchScrapeMutation.isPending ? '提交中…' : '批量补全'}
            </span>
          </button>

          {/* 5 格式导出 */}
          {exportablePlaylistName && (
            <div className="relative">
              <button
                type="button"
                onClick={() => setExportOpen((prev) => !prev)}
                className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: exportOpen
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  color: exportOpen
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                <Download className="h-3.5 w-3.5" />
                <span>导出</span>
              </button>
              {exportOpen && (
                <div
                  className="absolute right-0 top-9 z-30 w-56 rounded-lg border p-2 text-xs shadow-lg"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-strong)',
                  }}
                >
                  <div
                    className="mb-1.5 flex items-center justify-between border-b pb-1.5 text-[11px]"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <span style={{ color: 'var(--text-muted)' }}>路径模式</span>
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
                            exportablePlaylistName,
                            opt.format,
                            exportPathMode,
                          )
                        }
                        className="flex w-full flex-col rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                      >
                        <span className="font-medium">{opt.label}</span>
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
          )}

          {/* 删除已持久化歌单 */}
          {target.type === 'stored' &&
            (storedDetail?.kind === 'static' ||
              storedDetail?.kind === 'folder') && (
              <button
                type="button"
                disabled={unpinOrDeleteMutation.isPending}
                onClick={() => unpinOrDeleteMutation.mutate(target.name)}
                title="删除歌单（不会删除磁盘上的音频文件）"
                aria-label={`删除 ${target.name}`}
                className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-md border hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                <Trash2 className="h-3.5 w-3.5" />
              </button>
            )}

          <button
            type="button"
            disabled={sortedSongs.length === 0}
            onClick={() => handlePlayAll(0)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
            style={{
              background: 'var(--accent-primary)',
              color: '#fff',
            }}
          >
            <Play className="h-3.5 w-3.5 fill-current" />
            <span>播放全部</span>
          </button>
        </div>
      </div>

      {/* 若当前文件夹下还有嵌套子目录（例如 Singer 下的各歌手目录），提供一行紧凑子目录胶囊快跳 */}
      {target.type === 'folder' &&
        folderDetail &&
        folderDetail.subfolders.length > 0 && (
          <div
            className="flex shrink-0 flex-wrap items-center gap-1.5 border-b px-4 py-2"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-canvas)',
            }}
          >
            <span
              className="mr-1 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              子目录 ({folderDetail.subfolders.length})：
            </span>
            {folderDetail.subfolders.map((sub) => (
              <button
                key={sub.relative_dir}
                type="button"
                onClick={() =>
                  onSelectTarget({
                    type: 'folder',
                    rootId: target.rootId,
                    relativeDir: sub.relative_dir,
                    label: sub.name,
                  })
                }
                className="melo-pressable inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-[11px] hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Folder className="h-3 w-3 opacity-70" />
                <span>{sub.name}</span>
                <span
                  className="font-mono-num text-[10px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {sub.song_count}
                </span>
              </button>
            ))}
          </div>
        )}

      {/* 歌单收听统计条（播放次数 / 完播 / 探索度 / Top 5） */}
      {sortedSongs.length > 0 && (
        <div
          className="shrink-0 border-b px-4 py-2"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
          }}
        >
          <ContextStatsStrip
            contextKind={target.type === 'stored' ? 'playlist' : 'folder'}
            contextKey={viewKey}
            songIds={sortedSongs.map((s) => s.id)}
            onInspectSong={onInspectSong}
          />
        </div>
      )}

      {/* 全宽统一可排序虚拟滚动曲目表（支持平铺 / 按专辑 / 按艺人折叠分组） */}
      <TrackTable
        songs={sortedSongs}
        sortBy={sortBy}
        sortOrder={sortOrder}
        onToggleColumnSort={toggleColumnSort}
        onPlayRow={handlePlayAll}
        groupMode={groupMode}
        collapsedGroups={collapsedGroups}
        onToggleGroupCollapse={handleToggleGroupCollapse}
        onPlayGroup={handlePlayGroup}
        onPlayGroupedTrack={handlePlayGroupedTrack}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
        showRelativePath={isFolderKind}
        isLoading={isLoading}
        loadingText="正在加载歌单曲目…"
        errorText={
          errorObj
            ? `加载歌单失败：${errorObj instanceof Error ? errorObj.message : String(errorObj)}`
            : null
        }
        emptyText="该歌单当前暂无曲目"
      />
    </section>
  )
}
