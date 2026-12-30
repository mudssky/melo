import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import {
  ArrowDown,
  ArrowUp,
  ChevronRight,
  Clock,
  Copy,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  ImageOff,
  ImagePlus,
  LayoutGrid,
  LayoutList,
  ListMusic,
  MoreHorizontal,
  Play,
  Plus,
  Search,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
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
  PLAYLIST_EXPORT_FORMATS,
  type PlaylistFileFormat,
  type PlaylistSummary,
  unwrapApiData,
} from '../../api/client'
import {
  MOTION_DURATION,
  MOTION_EASE,
  ModalShell,
  MotionTabIndicator,
} from '../../components/MotionPrimitives'
import { usePlayerStore } from '../player/playerStore'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { PlaylistCoverCollage } from './PlaylistCoverCollage'
import { PlaylistDetailView, type PlaylistTarget } from './PlaylistDetailView'
import { PlaylistImportModal } from './PlaylistImportModal'
import {
  computePlaylistGridMetrics,
  defaultOrderForPlaylistSort,
  filterAndSortPlaylists,
  formatPlaylistUpdatedDate,
  formatTotalDuration,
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

const MAX_PLAYLIST_COVER_BYTES = 10 * 1024 * 1024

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

const VIEW_MODE_OPTIONS: readonly {
  id: PlaylistWallViewMode
  label: string
  hint: string
  icon: typeof LayoutGrid
}[] = [
  {
    id: 'grid',
    label: '封面卡片墙',
    hint: '封面大卡片墙（默认 · 2×2 智能拼贴）',
    icon: LayoutGrid,
  },
  {
    id: 'list',
    label: '紧凑详情列表',
    hint: '紧凑详情列表（高密度单行检索与排序）',
    icon: LayoutList,
  },
]

function PlaylistKindBadge({
  kind,
  overlay = false,
}: {
  kind: UnifiedPlaylistCard['kind']
  overlay?: boolean
}) {
  const label =
    kind === 'folder' ? '文件夹' : kind === 'smart' ? '智能' : '静态'
  const Icon =
    kind === 'folder' ? FolderOpen : kind === 'smart' ? Sparkles : ListMusic

  if (overlay) {
    return (
      <span
        className="pointer-events-none inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium backdrop-blur-md"
        style={{
          background: 'rgba(15, 23, 42, 0.56)',
          color: '#fff',
        }}
      >
        <Icon className="h-2.5 w-2.5" />
        <span>{label}</span>
      </span>
    )
  }

  return (
    <span
      className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
      style={{
        background:
          kind === 'folder' ? 'var(--accent-soft)' : 'var(--bg-elevated)',
        color:
          kind === 'folder' ? 'var(--accent-primary)' : 'var(--text-muted)',
      }}
    >
      <Icon className="h-2.5 w-2.5" />
      <span>{label}</span>
    </span>
  )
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
  const [newName, setNewName] = useState('')
  const [newDesc, setNewDesc] = useState('')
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

  const [containerWidth, setContainerWidth] = useState(960)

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

  useEffect(() => {
    if (activeTarget != null) return
    const el = scrollRef.current
    if (!el) return
    const measure = () => {
      const style = window.getComputedStyle(el)
      const padX =
        Number.parseFloat(style.paddingLeft || '0') +
        Number.parseFloat(style.paddingRight || '0')
      const next = Math.max(260, Math.floor(el.clientWidth - padX))
      if (next > 0) setContainerWidth(next)
    }
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const ro = new ResizeObserver(measure)
    ro.observe(el)
    return () => ro.disconnect()
  }, [activeTarget])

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
      setCreateOpen(false)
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
    if (file.size > MAX_PLAYLIST_COVER_BYTES) {
      onNotify('封面图片超过 10 MiB 上限，请压缩后再试')
      return
    }
    const reader = new FileReader()
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        uploadCoverMutation.mutate({
          name: targetName,
          coverBase64: reader.result,
        })
      }
    }
    reader.readAsDataURL(file)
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

  const renderMoreMenu = (card: UnifiedPlaylistCard, alignBottom = false) => {
    const stored = card.stored
    const menuOpen = openMenuKey === card.key
    return (
      <div className="relative">
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation()
            if (menuOpen) {
              setOpenMenuKey(null)
              setExportSubmenuOpen(false)
            } else {
              setOpenMenuKey(card.key)
              setExportSubmenuOpen(false)
            }
          }}
          title="更多操作"
          aria-label={`${card.name} 更多操作`}
          aria-expanded={menuOpen}
          className="rounded-md p-1.5 transition hover:bg-[var(--bg-hover)]"
          style={{
            color: menuOpen ? 'var(--accent-primary)' : 'var(--text-muted)',
          }}
        >
          <MoreHorizontal className="h-4 w-4" />
        </button>

        <AnimatePresence>
          {menuOpen && (
            <m.div
              key="playlist-card-menu"
              role="menu"
              aria-label={`${card.name} 快捷菜单`}
              onClick={(e) => e.stopPropagation()}
              onKeyDown={(e) => e.stopPropagation()}
              initial={{ opacity: 0, y: alignBottom ? 6 : -6, scale: 0.95 }}
              animate={{ opacity: 1, y: 0, scale: 1 }}
              exit={{ opacity: 0, y: alignBottom ? 4 : -4, scale: 0.96 }}
              transition={{
                duration: MOTION_DURATION.instant,
                ease: MOTION_EASE,
              }}
              className={`absolute right-0 z-40 w-52 rounded-lg border p-1.5 text-xs shadow-lg ${
                alignBottom ? 'bottom-9' : 'top-9'
              }`}
              style={{
                transformOrigin: alignBottom ? 'bottom right' : 'top right',
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-strong)',
                boxShadow: 'var(--shadow-overlay)',
              }}
            >
              {exportSubmenuOpen && stored ? (
                <div>
                  <div
                    className="mb-1.5 flex items-center justify-between border-b px-1.5 pb-1.5 text-[11px]"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <button
                      type="button"
                      onClick={() => setExportSubmenuOpen(false)}
                      className="font-medium hover:underline"
                      style={{ color: 'var(--accent-primary)' }}
                    >
                      ← 返回
                    </button>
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
                            stored.name,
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
              ) : (
                <div className="space-y-0.5">
                  <button
                    type="button"
                    role="menuitem"
                    onClick={() => void handlePlayCard(card)}
                    className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                  >
                    <Play className="h-3.5 w-3.5 opacity-80" />
                    <span>立即播放</span>
                  </button>

                  {stored && (
                    <>
                      <button
                        type="button"
                        role="menuitem"
                        disabled={uploadCoverMutation.isPending}
                        onClick={() => triggerCoverUpload(stored.name)}
                        className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                      >
                        <ImagePlus className="h-3.5 w-3.5 opacity-80" />
                        <span>
                          {stored.cover_blob_sha256
                            ? '更换封面'
                            : '上传自定义封面'}
                        </span>
                      </button>

                      {stored.cover_blob_sha256 && (
                        <button
                          type="button"
                          role="menuitem"
                          disabled={removeCoverMutation.isPending}
                          onClick={() =>
                            removeCoverMutation.mutate(stored.name)
                          }
                          className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                        >
                          <ImageOff className="h-3.5 w-3.5 opacity-80" />
                          <span>清除自定义封面</span>
                        </button>
                      )}

                      {(stored.kind === 'folder' ||
                        stored.kind === 'smart') && (
                        <button
                          type="button"
                          role="menuitem"
                          disabled={snapshotMutation.isPending}
                          onClick={() => snapshotMutation.mutate(stored.name)}
                          className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                        >
                          <Copy className="h-3.5 w-3.5 opacity-80" />
                          <span>另存为静态歌单</span>
                        </button>
                      )}

                      <button
                        type="button"
                        role="menuitem"
                        onClick={() => setExportSubmenuOpen(true)}
                        className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                      >
                        <span className="inline-flex items-center gap-2">
                          <Download className="h-3.5 w-3.5 opacity-80" />
                          <span>导出歌单</span>
                        </span>
                        <ChevronRight className="h-3 w-3 opacity-60" />
                      </button>

                      {(stored.kind === 'static' ||
                        stored.kind === 'folder') && (
                        <div
                          className="mt-1 border-t pt-1"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          <button
                            type="button"
                            role="menuitem"
                            disabled={deleteMutation.isPending}
                            onClick={() => deleteMutation.mutate(stored.name)}
                            className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-red-500 hover:bg-red-500/10 disabled:opacity-50"
                          >
                            <Trash2 className="h-3.5 w-3.5" />
                            <span>删除歌单</span>
                          </button>
                        </div>
                      )}
                    </>
                  )}
                </div>
              )}
            </m.div>
          )}
        </AnimatePresence>
      </div>
    )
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

      {/* 顶栏：筛选胶囊 + 搜索 + 排序 + 视图切换 + 新建/导入 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-4 py-2.5"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-canvas)',
        }}
      >
        <div className="flex flex-wrap items-center gap-1.5">
          {(
            [
              ['all', `全部 (${unifiedCards.length})`],
              ['custom', `自建与导入 (${customCount})`],
              ['folder', `文件夹 (${folderCount})`],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              onClick={() => setFilter(key)}
              className="rounded-full border px-3 py-1 text-xs transition"
              style={{
                background:
                  filter === key ? 'var(--bg-surface)' : 'transparent',
                borderColor:
                  filter === key
                    ? 'var(--border-strong)'
                    : 'var(--border-subtle)',
                color:
                  filter === key
                    ? 'var(--text-primary)'
                    : 'var(--text-secondary)',
                fontWeight: filter === key ? 500 : 400,
              }}
            >
              {label}
            </button>
          ))}

          {roots.length > 1 && (
            <select
              aria-label="选择曲库根目录"
              value={activeRootId ?? ''}
              onChange={(e) => {
                const next = Number(e.target.value)
                setSelectedRootId(Number.isFinite(next) ? next : undefined)
              }}
              className="h-7 rounded-full border px-2.5 text-xs outline-none"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              {roots.map((r) => (
                <option key={r.id} value={r.id}>
                  {r.name} ({r.song_count})
                </option>
              ))}
            </select>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {/* 搜索框 */}
          <div className="relative">
            <Search
              className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2 opacity-60"
              style={{ color: 'var(--text-muted)' }}
            />
            <input
              type="search"
              value={searchInput}
              onChange={(e) => setSearchInput(e.target.value)}
              placeholder="搜索歌单…"
              aria-label="搜索歌单"
              className="h-8 w-40 rounded-md border pr-6 pl-8 text-xs outline-none transition focus:w-52 focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            {searchInput && (
              <button
                type="button"
                aria-label="清空歌单搜索"
                onClick={() => setSearchInput('')}
                className="absolute top-1/2 right-1.5 -translate-y-1/2 rounded p-0.5 hover:bg-[var(--bg-hover)]"
                style={{ color: 'var(--text-muted)' }}
              >
                <X className="h-3 w-3" />
              </button>
            )}
          </div>

          {/* 排序选择 */}
          <select
            aria-label="歌单排序方式"
            value={sort}
            onChange={(e) =>
              handleSelectSort(e.target.value as PlaylistWallSort)
            }
            className="h-8 rounded-md border px-2 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <option value="recent">最近更新</option>
            <option value="count">曲目最多</option>
            <option value="name">按名称</option>
          </select>

          {/* 双视图切换（大封面卡片墙 / 紧凑详情列表） */}
          <fieldset
            aria-label="歌单展示视图"
            className="inline-flex h-8 items-center rounded-md border p-0.5"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {VIEW_MODE_OPTIONS.map((opt) => {
              const Icon = opt.icon
              const active = viewMode === opt.id
              return (
                <button
                  key={opt.id}
                  type="button"
                  title={opt.hint}
                  aria-label={opt.label}
                  aria-pressed={active}
                  onClick={() => handleSelectViewMode(opt.id)}
                  className="relative inline-flex h-7 items-center gap-1 rounded px-2 text-xs transition-colors"
                  style={{
                    color: active
                      ? 'var(--accent-primary)'
                      : 'var(--text-muted)',
                  }}
                >
                  {active && (
                    <MotionTabIndicator
                      layoutId="playlist-wall-view-mode"
                      className="rounded"
                      style={{ background: 'var(--accent-soft)' }}
                    />
                  )}
                  <Icon className="relative z-10 h-3.5 w-3.5" />
                </button>
              )
            })}
          </fieldset>

          {miscCount > 0 && (
            <button
              type="button"
              onClick={() => setShowMiscFolders((prev) => !prev)}
              className="inline-flex h-8 items-center gap-1 rounded-md border px-2.5 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              {showMiscFolders ? (
                <>
                  <EyeOff className="h-3.5 w-3.5" />
                  <span>隐藏杂项</span>
                </>
              ) : (
                <>
                  <Eye className="h-3.5 w-3.5" />
                  <span>显示杂项 (+{miscCount})</span>
                </>
              )}
            </button>
          )}
          <button
            type="button"
            onClick={() => setSmartBuilderOpen(true)}
            className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md border px-3 text-xs font-medium transition hover:border-[var(--accent-primary)]"
            style={{
              background: 'var(--accent-soft)',
              borderColor: 'var(--accent-primary)',
              color: 'var(--accent-primary)',
            }}
          >
            <Sparkles className="h-3.5 w-3.5" />
            <span>智能拉歌</span>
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
          <button
            type="button"
            onClick={() => setCreateOpen(true)}
            className="melo-pressable inline-flex h-8 items-center gap-1 rounded-md px-3 text-xs font-medium"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            <Plus className="h-3.5 w-3.5" />
            <span>新建歌单</span>
          </button>
        </div>
      </div>

      {/* 紧凑详情列表模式的可点击排序表头 */}
      {viewMode === 'list' && !isLoading && visibleCards.length > 0 && (
        <div
          className="grid shrink-0 grid-cols-[minmax(0,1fr)_88px_88px_108px_104px_82px] items-center gap-2 border-b px-6 py-2 text-[11px] font-medium"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-muted)',
          }}
        >
          <button
            type="button"
            onClick={() => handleToggleColumnSort('name')}
            className="inline-flex items-center gap-1 text-left hover:text-[var(--text-primary)]"
          >
            <span>歌单</span>
            {sort === 'name' &&
              (sortOrder === 'asc' ? (
                <ArrowUp className="h-3 w-3" />
              ) : (
                <ArrowDown className="h-3 w-3" />
              ))}
          </button>
          <span>类型</span>
          <button
            type="button"
            onClick={() => handleToggleColumnSort('count')}
            className="inline-flex items-center justify-end gap-1 hover:text-[var(--text-primary)]"
          >
            <span>曲目</span>
            {sort === 'count' &&
              (sortOrder === 'asc' ? (
                <ArrowUp className="h-3 w-3" />
              ) : (
                <ArrowDown className="h-3 w-3" />
              ))}
          </button>
          <span className="inline-flex items-center justify-end gap-1">
            <Clock className="h-3 w-3 opacity-70" />
            <span>总时长</span>
          </span>
          <button
            type="button"
            onClick={() => handleToggleColumnSort('recent')}
            className="inline-flex items-center justify-end gap-1 hover:text-[var(--text-primary)]"
          >
            <span>更新</span>
            {sort === 'recent' &&
              (sortOrder === 'asc' ? (
                <ArrowUp className="h-3 w-3" />
              ) : (
                <ArrowDown className="h-3 w-3" />
              ))}
          </button>
          <span className="text-right">操作</span>
        </div>
      )}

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
                    <div
                      className="group grid h-full grid-cols-[minmax(0,1fr)_88px_88px_108px_104px_82px] items-center gap-2 rounded-[10px] border px-3 transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]/45"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <button
                        type="button"
                        onClick={() => onSelectTarget(card.target)}
                        className="flex min-w-0 items-center gap-3 text-left"
                      >
                        <PlaylistCoverCollage
                          name={card.name}
                          kind={card.kind}
                          customCoverUrl={card.customCoverUrl}
                          coverSongIds={card.coverSongIds}
                          compact
                          className="h-11 w-11 shrink-0 rounded-md"
                        />
                        <div className="min-w-0 flex-1">
                          <div className="truncate text-[13px] font-semibold">
                            {card.name}
                          </div>
                          <div
                            className="truncate text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {card.subtitle}
                          </div>
                        </div>
                      </button>

                      <div>
                        <PlaylistKindBadge kind={card.kind} />
                      </div>

                      <div
                        className="font-mono-num text-right text-xs"
                        style={{ color: 'var(--text-secondary)' }}
                      >
                        {card.count} 首
                      </div>

                      <div
                        className="font-mono-num text-right text-xs"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {formatTotalDuration(card.totalDurationSeconds)}
                      </div>

                      <div
                        className="font-mono-num text-right text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {formatPlaylistUpdatedDate(card.updatedAt)}
                      </div>

                      <div className="flex items-center justify-end gap-0.5">
                        <button
                          type="button"
                          onClick={() => void handlePlayCard(card)}
                          title={`播放 ${card.name}`}
                          aria-label={`播放 ${card.name}`}
                          className="rounded-md p-1.5 opacity-80 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] hover:opacity-100"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          <Play className="h-3.5 w-3.5 fill-current" />
                        </button>
                        {renderMoreMenu(card, nearBottom)}
                      </div>
                    </div>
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
                    <div
                      key={card.key}
                      className="melo-card-lift group relative flex flex-col rounded-[12px] border p-2.5 hover:border-[var(--border-strong)]"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      {/* 1:1 大封面（支持自定义高清图与 0~4 张自适应智能拼贴） */}
                      <div className="relative aspect-square w-full overflow-hidden rounded-[8px]">
                        <button
                          type="button"
                          onClick={() => onSelectTarget(card.target)}
                          aria-label={`打开歌单 ${card.name}`}
                          className="block h-full w-full text-left"
                        >
                          <PlaylistCoverCollage
                            name={card.name}
                            kind={card.kind}
                            customCoverUrl={card.customCoverUrl}
                            coverSongIds={card.coverSongIds}
                            className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
                          />
                        </button>

                        {/* 右上角轻盈类型微标 */}
                        <div className="absolute top-2 right-2">
                          <PlaylistKindBadge kind={card.kind} overlay />
                        </div>

                        {/* 悬停右下角醒目圆形「一键播放」 */}
                        <button
                          type="button"
                          onClick={(e) => {
                            e.stopPropagation()
                            void handlePlayCard(card)
                          }}
                          title={`一键播放 ${card.name}`}
                          aria-label={`播放 ${card.name}`}
                          className="melo-pressable absolute right-2.5 bottom-2.5 flex h-10 w-10 translate-y-1.5 items-center justify-center rounded-full opacity-0 shadow-lg transition duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus:translate-y-0 focus:opacity-100"
                          style={{
                            background: 'var(--accent-primary)',
                            color: '#fff',
                          }}
                        >
                          <Play className="ml-0.5 h-4 w-4 fill-current" />
                        </button>
                      </div>

                      {/* 底部精简信息区 + 右侧 `···` 快捷菜单 */}
                      <div className="mt-2.5 flex items-start justify-between gap-1.5 px-0.5">
                        <button
                          type="button"
                          onClick={() => onSelectTarget(card.target)}
                          className="min-w-0 flex-1 text-left"
                        >
                          <div className="truncate text-[13px] font-semibold">
                            {card.name}
                          </div>
                          <div
                            className="font-mono-num mt-0.5 flex items-center gap-1 truncate text-[11px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            <span>{card.count} 首</span>
                            <span className="opacity-45">·</span>
                            <span>
                              {formatTotalDuration(card.totalDurationSeconds)}
                            </span>
                          </div>
                        </button>
                        {renderMoreMenu(card, isLastRow && rowCount > 1)}
                      </div>
                    </div>
                  ))}
                </div>
              )
            })}
          </div>
        )}
      </div>

      {/* 居中新建歌单弹窗（接入统一 ModalShell 进退场） */}
      <ModalShell
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        ariaLabel="新建歌单"
        backdropAriaLabel="关闭新建歌单弹窗"
        zIndexClassName="z-[65]"
        panelClassName="w-[420px] max-w-full overflow-hidden rounded-[14px] border"
      >
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (newName.trim()) createMutation.mutate()
          }}
        >
          <div
            className="flex items-center justify-between border-b px-4 py-3"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            <h3 className="text-sm font-semibold">新建歌单</h3>
            <button
              type="button"
              onClick={() => setCreateOpen(false)}
              aria-label="关闭"
              className="rounded p-1 hover:bg-[var(--bg-hover)]"
            >
              <X className="h-4 w-4" />
            </button>
          </div>
          <div className="space-y-3 p-4">
            <div>
              <label
                htmlFor="new-playlist-name"
                className="mb-1 block text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                歌单名称
              </label>
              <input
                id="new-playlist-name"
                value={newName}
                onChange={(e) => setNewName(e.target.value)}
                placeholder="例如：深夜听歌、运动精选"
                className="h-9 w-full rounded-md border px-3 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
            <div>
              <label
                htmlFor="new-playlist-desc"
                className="mb-1 block text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                歌单简介（可选）
              </label>
              <textarea
                id="new-playlist-desc"
                rows={2}
                value={newDesc}
                onChange={(e) => setNewDesc(e.target.value)}
                placeholder="写点备注或心情…"
                className="w-full rounded-md border px-3 py-2 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
            </div>
          </div>
          <div
            className="flex justify-end gap-2 border-t px-4 py-3"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            <button
              type="button"
              onClick={() => setCreateOpen(false)}
              className="rounded-md border px-3 py-1.5 text-xs hover:bg-[var(--bg-hover)]"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              取消
            </button>
            <button
              type="submit"
              disabled={createMutation.isPending || !newName.trim()}
              className="rounded-md px-3.5 py-1.5 text-xs font-medium disabled:opacity-50"
              style={{
                background: 'var(--accent-primary)',
                color: '#fff',
              }}
            >
              {createMutation.isPending ? '创建中…' : '创建'}
            </button>
          </div>
        </form>
      </ModalShell>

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
