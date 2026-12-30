import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  lazy,
  Suspense,
  useCallback,
  useDeferredValue,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react'
import {
  buildPlaylistCoverUrl,
  createApiClient,
  downloadPlaylistExport,
  type ExportPathMode,
  type LibraryFolderItem,
  type PlaylistFileFormat,
  type PlaylistSummary,
  unwrapApiData,
} from '../../api/client'
import { getErrorMessage, readImageFileAsDataUrl } from '../../lib/format'
import { useContainerInnerWidth } from '../../lib/useContainerInnerWidth'
import { usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { CreatePlaylistModal } from './CreatePlaylistModal'
import { PlaylistDetailView, type PlaylistTarget } from './PlaylistDetailView'
import { PlaylistImportModal } from './PlaylistImportModal'
import {
  type PlaylistCardMenuContext,
  PlaylistWallGridCard,
  PlaylistWallListRow,
} from './PlaylistWallItems'
import { PlaylistWallToolbar } from './PlaylistWallToolbar'
import {
  computePlaylistGridMetrics,
  defaultOrderForPlaylistSort,
  filterAndSortPlaylists,
  PLAYLIST_WALL_ORDER_STORAGE_KEY,
  PLAYLIST_WALL_SORT_STORAGE_KEY,
  PLAYLIST_WALL_VIEW_STORAGE_KEY,
  type PlaylistWallFilter,
  type PlaylistWallSort,
  type PlaylistWallSortOrder,
  type PlaylistWallViewMode,
  parsePlaylistWallSort,
  parsePlaylistWallSortOrder,
  parsePlaylistWallViewMode,
} from './playlistWallLayout'
import type { TagEditTarget } from './TagEditorDrawer'
import { trackRowToPlayable } from './TrackTable'

/** 默认隐藏的杂项目录名（可随时一键显示）。 */
export const DEFAULT_MISC_FOLDERS = new Set(['others', 'trashsongs', 'trash'])

const LazySmartPlaylistBuilderModal = lazy(() =>
  import('./SmartPlaylistBuilderModal').then((m) => ({
    default: m.SmartPlaylistBuilderModal,
  })),
)

/** 统一合并后的歌单卡片数据模型（自建/导入/智能歌单与曲库文件夹歌单平等共存，自动去重）。 */
export interface UnifiedPlaylistCard {
  key: string
  name: string
  count: number
  /** 累计总时长（秒）。 */
  totalDurationSeconds: number
  /** 最近更新时间（RFC3339；自建歌单取 `playlists.updated_at`，未固定文件夹取曲目最新 `added_at`）。 */
  updatedAt: string | null
  /** 已上传自定义封面 URL（若存在优先满幅展示）。 */
  customCoverUrl: string | null
  /** 后端去重挑选的最多 4 个代表曲目封面 ID。 */
  coverSongIds: number[]
  subtitle: string
  kind: 'static' | 'smart' | 'folder'
  target: PlaylistTarget
  /** 已持久化在 DB 中的歌单摘要（可导出/删除/快照/换封面）。 */
  stored?: PlaylistSummary
  /** 未显式固定但直接映射自曲库目录的文件夹项。 */
  folderSource?: { rootId: number; item: LibraryFolderItem }
}

/**
 * 将已持久化歌单与曲库一级目录合并去重为单一歌单列表（供总览墙与侧边栏直达列表共用）。
 *
 * # 参数
 * - `storedPlaylists`：后端 `/api/playlists` 返回的持久化歌单
 * - `rootId`：当前曲库根目录 ID
 * - `subfolders`：当前曲库根的一级子文件夹
 * - `includeMisc`：是否包含 `Others` / `TrashSongs` 等杂项目录
 *
 * # 返回值
 * - `UnifiedPlaylistCard[]`：合并去重后的统一歌单列表
 */
export function buildUnifiedPlaylists(
  storedPlaylists: readonly PlaylistSummary[],
  rootId: number | undefined,
  subfolders: readonly LibraryFolderItem[],
  includeMisc = false,
): UnifiedPlaylistCard[] {
  const result: UnifiedPlaylistCard[] = []
  const coveredDirs = new Set<string>()

  for (const pl of storedPlaylists) {
    if (pl.kind === 'folder' && pl.folder_spec) {
      coveredDirs.add(
        `${pl.folder_spec.root_id}:${pl.folder_spec.relative_dir}`,
      )
    }
    const kind: UnifiedPlaylistCard['kind'] =
      pl.kind === 'folder' ? 'folder' : pl.kind === 'smart' ? 'smart' : 'static'
    result.push({
      key: `stored:${pl.name}`,
      name: pl.name,
      count: pl.count,
      totalDurationSeconds: pl.total_duration_seconds ?? 0,
      updatedAt: pl.updated_at ?? null,
      customCoverUrl: pl.cover_blob_sha256
        ? buildPlaylistCoverUrl(pl.name, pl.cover_blob_sha256)
        : null,
      coverSongIds: pl.cover_song_ids ?? [],
      subtitle:
        pl.kind === 'folder' && pl.folder_spec
          ? `目录 · ${pl.folder_spec.relative_dir || '/'}`
          : pl.description ||
            (pl.kind === 'smart' ? '智能规则歌单' : '自建歌单'),
      kind,
      target: { type: 'stored', name: pl.name },
      stored: pl,
    })
  }

  if (rootId != null) {
    for (const folder of subfolders) {
      if (!includeMisc && DEFAULT_MISC_FOLDERS.has(folder.name.toLowerCase())) {
        continue
      }
      if (coveredDirs.has(`${rootId}:${folder.relative_dir}`)) {
        continue
      }
      result.push({
        key: `folder:${rootId}:${folder.relative_dir}`,
        name: folder.name,
        count: folder.song_count,
        totalDurationSeconds: folder.total_duration_seconds ?? 0,
        updatedAt: folder.updated_at ?? null,
        customCoverUrl: null,
        coverSongIds: folder.cover_song_ids ?? [],
        subtitle: `目录 · ${folder.relative_dir}`,
        kind: 'folder',
        target: {
          type: 'folder',
          rootId,
          relativeDir: folder.relative_dir,
          label: folder.name,
        },
        folderSource: { rootId, item: folder },
      })
    }
  }

  return result
}

interface PlaylistsViewProps {
  activeTarget: PlaylistTarget | null
  onSelectTarget: (target: PlaylistTarget | null) => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 统一歌单中心（总览墙 + 详情页）：
 * - 默认呈现 1:1 大封面卡片墙（支持自定义高清封面与 0~4 张自适应智能拼贴），可一键切换紧凑详情列表并记忆偏好；
 * - 顶栏提供筛选、搜索、排序与视图切换；卡片悬停右下角一键播放，其余低频操作（换封面/另存静态/导出/删除）收纳进 `···` 快捷菜单；
 * - 接入 `@tanstack/react-virtual` 虚拟滚动与图片异步懒加载。
 *
 * # 参数
 * - `activeTarget`：当前打开的歌单目标（`null` 表示歌单总览墙）
 * - `onSelectTarget`：切换目标回调
 * - `onEditTags`：打开「编辑歌曲信息」抽屉回调
 * - `onInspectSong`：查看曲目听歌足迹抽屉回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlaylistsView({
  activeTarget,
  onSelectTarget,
  onEditTags,
  onInspectSong,
  onNotify,
}: PlaylistsViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)
  const scrollRef = useRef<HTMLDivElement | null>(null)
  const coverInputRef = useRef<HTMLInputElement | null>(null)
  const [coverUploadTarget, setCoverUploadTarget] = useState<string | null>(
    null,
  )

  const [filter, setFilter] = useState<PlaylistWallFilter>('all')
  const [smartBuilderOpen, setSmartBuilderOpen] = useState(false)
  const [searchInput, setSearchInput] = useState('')
  const deferredSearch = useDeferredValue(searchInput)
  const [viewMode, setViewMode] = useState<PlaylistWallViewMode>(() =>
    parsePlaylistWallViewMode(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(PLAYLIST_WALL_VIEW_STORAGE_KEY)
        : null,
    ),
  )
  const [sort, setSort] = useState<PlaylistWallSort>(() =>
    parsePlaylistWallSort(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(PLAYLIST_WALL_SORT_STORAGE_KEY)
        : null,
    ),
  )
  const [sortOrder, setSortOrder] = useState<PlaylistWallSortOrder>(() => {
    const initialSort = parsePlaylistWallSort(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(PLAYLIST_WALL_SORT_STORAGE_KEY)
        : null,
    )
    return parsePlaylistWallSortOrder(
      typeof window !== 'undefined'
        ? window.localStorage.getItem(PLAYLIST_WALL_ORDER_STORAGE_KEY)
        : null,
      initialSort,
    )
  })

  const [createOpen, setCreateOpen] = useState(false)
  const [importOpen, setImportOpen] = useState(false)
  const [selectedRootId, setSelectedRootId] = useState<number | undefined>(
    undefined,
  )
  const [showMiscFolders, setShowMiscFolders] = useState(false)

  // 单一 `···` 快捷菜单状态（避免多卡片菜单重叠）
  const [openMenuKey, setOpenMenuKey] = useState<string | null>(null)
  const [exportSubmenuOpen, setExportSubmenuOpen] = useState(false)
  const [exportPathMode, setExportPathMode] =
    useState<ExportPathMode>('relative')

  const containerWidth = useContainerInnerWidth(scrollRef, activeTarget == null)

  const handleSelectViewMode = useCallback((next: PlaylistWallViewMode) => {
    setViewMode(next)
    setOpenMenuKey(null)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(PLAYLIST_WALL_VIEW_STORAGE_KEY, next)
    }
  }, [])

  const handleSelectSort = useCallback((nextSort: PlaylistWallSort) => {
    const nextOrder = defaultOrderForPlaylistSort(nextSort)
    setSort(nextSort)
    setSortOrder(nextOrder)
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(PLAYLIST_WALL_SORT_STORAGE_KEY, nextSort)
      window.localStorage.setItem(PLAYLIST_WALL_ORDER_STORAGE_KEY, nextOrder)
    }
  }, [])

  const handleToggleColumnSort = useCallback(
    (column: PlaylistWallSort) => {
      if (sort === column) {
        const flipped: PlaylistWallSortOrder =
          sortOrder === 'asc' ? 'desc' : 'asc'
        setSortOrder(flipped)
        if (typeof window !== 'undefined') {
          window.localStorage.setItem(PLAYLIST_WALL_ORDER_STORAGE_KEY, flipped)
        }
      } else {
        handleSelectSort(column)
      }
    },
    [sort, sortOrder, handleSelectSort],
  )

  useEffect(() => {
    if (!openMenuKey) return
    const closeMenu = () => {
      setOpenMenuKey(null)
      setExportSubmenuOpen(false)
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeMenu()
    }
    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('click', closeMenu)
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('click', closeMenu)
    }
  }, [openMenuKey])

  const { data: playlists = [], isLoading: playlistsLoading } = useQuery({
    queryKey: ['playlists'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists')
      return unwrapApiData(resp)
    },
  })

  const { data: folderOverview, isLoading: foldersLoading } = useQuery({
    queryKey: ['library-folders-overview', selectedRootId ?? 'default'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/folders', {
        params: {
          query: {
            root_id: selectedRootId,
            recursive: false,
          },
        },
      })
      return unwrapApiData(resp)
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
      setOpenMenuKey(null)
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({
        queryKey: ['library-folders-overview'],
      })
      onNotify(`已删除歌单「${res.name}」`)
    },
    onError: (err) => {
      onNotify(`删除失败：${err instanceof Error ? err.message : String(err)}`)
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
      setOpenMenuKey(null)
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已另存为静态歌单「${res.name}」（${res.count} 首）`)
    },
    onError: (err) => {
      onNotify(
        `另存快照失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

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
      setOpenMenuKey(null)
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
      setOpenMenuKey(null)
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      void queryClient.invalidateQueries({
        queryKey: ['playlist-detail', res.name],
      })
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      onNotify(`已清除歌单「${res.name}」自定义封面`)
    },
    onError: (err) => {
      onNotify(
        `清除封面失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const roots = folderOverview?.roots ?? []
  const activeRootId = folderOverview?.current_root_id ?? undefined
  const allSubfolders = folderOverview?.subfolders ?? []

  const miscCount = useMemo(
    () =>
      allSubfolders.filter((f) =>
        DEFAULT_MISC_FOLDERS.has(f.name.toLowerCase()),
      ).length,
    [allSubfolders],
  )

  const unifiedCards = useMemo(
    () =>
      buildUnifiedPlaylists(
        playlists,
        activeRootId,
        allSubfolders,
        showMiscFolders,
      ),
    [playlists, activeRootId, allSubfolders, showMiscFolders],
  )

  const visibleCards = useMemo(
    () =>
      filterAndSortPlaylists(
        unifiedCards,
        filter,
        deferredSearch,
        sort,
        sortOrder,
      ),
    [unifiedCards, filter, deferredSearch, sort, sortOrder],
  )

  const metrics = useMemo(
    () => computePlaylistGridMetrics(containerWidth, viewMode),
    [containerWidth, viewMode],
  )

  const rowCount = useMemo(
    () =>
      viewMode === 'list'
        ? visibleCards.length
        : Math.ceil(visibleCards.length / metrics.columns),
    [visibleCards.length, viewMode, metrics.columns],
  )

  const rowVirtualizer = useVirtualizer({
    count: rowCount,
    getScrollElement: () => scrollRef.current,
    estimateSize: () => metrics.rowHeight,
    overscan: 4,
  })

  useEffect(() => {
    if (metrics.rowHeight > 0 && viewMode) {
      rowVirtualizer.measure()
    }
  }, [metrics.rowHeight, viewMode, rowVirtualizer])

  const handlePlayCard = useCallback(
    async (card: UnifiedPlaylistCard) => {
      setOpenMenuKey(null)
      try {
        const api = createApiClient()
        if (card.target.type === 'stored') {
          const resp = await api.GET('/api/playlists/preview', {
            params: { query: { name: card.target.name } },
          })
          const preview = unwrapApiData(resp)
          const list = preview.songs.map(trackRowToPlayable)
          if (list.length === 0) {
            onNotify(`歌单「${card.name}」当前为空`)
            return
          }
          playFromList(list, 0, `歌单 · ${card.name}`)
          onNotify(`开始播放歌单「${card.name}」（${list.length} 首）`)
        } else {
          const resp = await api.GET('/api/library/folders', {
            params: {
              query: {
                root_id: card.target.rootId,
                dir: card.target.relativeDir,
                recursive: true,
              },
            },
          })
          const detail = unwrapApiData(resp)
          const list = detail.songs.map(trackRowToPlayable)
          if (list.length === 0) {
            onNotify(`歌单「${card.name}」当前为空`)
            return
          }
          playFromList(list, 0, `歌单 · ${card.name}`)
          onNotify(`开始播放歌单「${card.name}」（${list.length} 首）`)
        }
      } catch (err) {
        onNotify(
          `加载歌单失败：${err instanceof Error ? err.message : String(err)}`,
        )
      }
    },
    [onNotify, playFromList],
  )

  const handleExport = async (
    name: string,
    format: PlaylistFileFormat,
    pathMode: ExportPathMode,
  ) => {
    setOpenMenuKey(null)
    setExportSubmenuOpen(false)
    try {
      const saved = await downloadPlaylistExport(name, format, pathMode)
      onNotify(`✓ 已导出 ${saved}`)
    } catch (err) {
      onNotify(`导出失败：${err instanceof Error ? err.message : String(err)}`)
    }
  }

  const triggerCoverUpload = (playlistName: string) => {
    setOpenMenuKey(null)
    setExportSubmenuOpen(false)
    setCoverUploadTarget(playlistName)
    if (coverInputRef.current) {
      coverInputRef.current.value = ''
      coverInputRef.current.click()
    }
  }

  const handleCoverFilePicked = (file: File | undefined) => {
    const targetName = coverUploadTarget
    setCoverUploadTarget(null)
    if (!file || !targetName) return
    void readImageFileAsDataUrl(file)
      .then((coverBase64) => {
        uploadCoverMutation.mutate({ name: targetName, coverBase64 })
      })
      .catch((err) => onNotify(getErrorMessage(err)))
  }

  if (activeTarget) {
    return (
      <PlaylistDetailView
        target={activeTarget}
        onSelectTarget={onSelectTarget}
        onEditTags={onEditTags}
        onInspectSong={onInspectSong}
        onNotify={onNotify}
      />
    )
  }

  const isLoading = playlistsLoading || foldersLoading
  const customCount = unifiedCards.filter((c) => c.kind !== 'folder').length
  const folderCount = unifiedCards.filter((c) => c.kind === 'folder').length
  const virtualRows = rowVirtualizer.getVirtualItems()

  const cardMenuContext: PlaylistCardMenuContext = {
    openMenuKey,
    exportSubmenuOpen,
    exportPathMode,
    onToggleMenu: (cardKey, isCurrentlyOpen) => {
      if (isCurrentlyOpen) {
        setOpenMenuKey(null)
        setExportSubmenuOpen(false)
      } else {
        setOpenMenuKey(cardKey)
        setExportSubmenuOpen(false)
      }
    },
    onSetExportSubmenuOpen: setExportSubmenuOpen,
    onSetExportPathMode: setExportPathMode,
    onPlayCard: (card) => {
      void handlePlayCard(card)
    },
    onTriggerCoverUpload: triggerCoverUpload,
    onRemoveCover: (playlistName) => removeCoverMutation.mutate(playlistName),
    onSnapshot: (playlistName) => snapshotMutation.mutate(playlistName),
    onExport: (name, format, pathMode) => {
      void handleExport(name, format, pathMode)
    },
    onDelete: (playlistName) => deleteMutation.mutate(playlistName),
    isUploadingCover: uploadCoverMutation.isPending,
    isRemovingCover: removeCoverMutation.isPending,
    isSnapshotting: snapshotMutation.isPending,
    isDeleting: deleteMutation.isPending,
  }

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 隐藏的自定义封面上传控件 */}
      <input
        ref={coverInputRef}
        type="file"
        accept="image/jpeg,image/png,image/webp"
        className="hidden"
        onChange={(e) => handleCoverFilePicked(e.target.files?.[0])}
      />

      <PlaylistWallToolbar
        totalCount={unifiedCards.length}
        customCount={customCount}
        folderCount={folderCount}
        filter={filter}
        onChangeFilter={setFilter}
        roots={roots}
        activeRootId={activeRootId}
        onChangeRootId={setSelectedRootId}
        searchInput={searchInput}
        onChangeSearchInput={setSearchInput}
        sort={sort}
        sortOrder={sortOrder}
        onSelectSort={handleSelectSort}
        onToggleColumnSort={handleToggleColumnSort}
        viewMode={viewMode}
        onSelectViewMode={handleSelectViewMode}
        miscCount={miscCount}
        showMiscFolders={showMiscFolders}
        onToggleMiscFolders={() => setShowMiscFolders((prev) => !prev)}
        onOpenSmartBuilder={() => setSmartBuilderOpen(true)}
        onOpenImport={() => setImportOpen(true)}
        onOpenCreate={() => setCreateOpen(true)}
        showListHeader={
          viewMode === 'list' && !isLoading && visibleCards.length > 0
        }
      />

      {/* 虚拟滚动主体 */}
      <div ref={scrollRef} className="flex-1 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载歌单…
          </div>
        ) : visibleCards.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            {searchInput.trim()
              ? `没有匹配「${searchInput.trim()}」的歌单`
              : '当前筛选下暂无歌单，可点击右上角「新建歌单」或「导入歌单」。'}
          </div>
        ) : (
          <div
            style={{
              height: `${rowVirtualizer.getTotalSize()}px`,
              width: '100%',
              position: 'relative',
            }}
          >
            {virtualRows.map((virtualRow) => {
              if (viewMode === 'list') {
                const card = visibleCards[virtualRow.index]
                if (!card) return null
                const rowMenuOpen = openMenuKey === card.key
                const nearBottom = virtualRow.index >= visibleCards.length - 3
                return (
                  <div
                    key={card.key}
                    style={{
                      position: 'absolute',
                      top: 0,
                      left: 0,
                      width: '100%',
                      height: `${metrics.rowHeight - metrics.gap}px`,
                      transform: `translateY(${virtualRow.start}px)`,
                      zIndex: rowMenuOpen ? 30 : 1,
                    }}
                  >
                    <PlaylistWallListRow
                      card={card}
                      alignBottom={nearBottom}
                      onSelectTarget={onSelectTarget}
                      menu={cardMenuContext}
                    />
                  </div>
                )
              }

              // 封面大卡片墙（默认视图）
              const startIdx = virtualRow.index * metrics.columns
              const rowCards = visibleCards.slice(
                startIdx,
                startIdx + metrics.columns,
              )
              const hasOpenMenuInRow = rowCards.some(
                (c) => openMenuKey === c.key,
              )
              const isLastRow = virtualRow.index >= rowCount - 1

              return (
                <div
                  key={virtualRow.index}
                  style={{
                    position: 'absolute',
                    top: 0,
                    left: 0,
                    width: '100%',
                    transform: `translateY(${virtualRow.start}px)`,
                    display: 'grid',
                    gridTemplateColumns: `repeat(${metrics.columns}, minmax(0, 1fr))`,
                    gap: `${metrics.gap}px`,
                    zIndex: hasOpenMenuInRow ? 30 : 1,
                  }}
                >
                  {rowCards.map((card) => (
                    <PlaylistWallGridCard
                      key={card.key}
                      card={card}
                      alignBottom={isLastRow && rowCount > 1}
                      onSelectTarget={onSelectTarget}
                      menu={cardMenuContext}
                    />
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>

      {/* 居中新建歌单弹窗（接入统一 ModalShell 进退场） */}
      <CreatePlaylistModal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        onNotify={onNotify}
      />

      <PlaylistImportModal
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onNotify={onNotify}
      />

      {smartBuilderOpen && (
        <Suspense fallback={null}>
          <LazySmartPlaylistBuilderModal
            open
            onClose={() => setSmartBuilderOpen(false)}
            onNotify={onNotify}
          />
        </Suspense>
      )}
    </section>
  )
}
