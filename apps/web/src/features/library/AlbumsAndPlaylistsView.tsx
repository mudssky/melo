import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Copy,
  Disc,
  Download,
  Eye,
  EyeOff,
  Folder,
  FolderOpen,
  ListMusic,
  Play,
  Plus,
  Sparkles,
  Trash2,
  Upload,
  X,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  createApiClient,
  downloadPlaylistExport,
  type ExportPathMode,
  type LibraryFolderItem,
  PLAYLIST_EXPORT_FORMATS,
  type PlaylistFileFormat,
  type PlaylistSummary,
  unwrapApiData,
} from '../../api/client'
import { coverFallbackGradient } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import { PlaylistDetailView, type PlaylistTarget } from './PlaylistDetailView'
import { PlaylistImportModal } from './PlaylistImportModal'
import type { TagEditTarget } from './TagEditorDrawer'
import { trackRowToPlayable } from './TrackTable'

/** 默认隐藏的杂项目录名（可随时一键显示）。 */
export const DEFAULT_MISC_FOLDERS = new Set(['others', 'trashsongs', 'trash'])

type PlaylistFilter = 'all' | 'custom' | 'folder'

/** 统一合并后的歌单卡片数据模型（自建/导入/智能歌单与曲库文件夹歌单平等共存，自动去重）。 */
export interface UnifiedPlaylistCard {
  key: string
  name: string
  count: number
  subtitle: string
  kind: 'static' | 'smart' | 'folder'
  target: PlaylistTarget
  /** 已持久化在 DB 中的歌单摘要（可导出/删除/快照）。 */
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
  activeTarget: PlaylistTarget | null
  onSelectTarget: (target: PlaylistTarget | null) => void
  onEditTags: (target: TagEditTarget) => void
  onNotify: (msg: string) => void
}

/**
 * 统一歌单中心：
 * - 所有歌单（自建静态、导入、智能、曲库文件夹）合入单一歌单墙，仅用轻量筛选与小图标区分；
 * - 顶栏不常驻丑陋的新建表单，点击「新建歌单」弹出居中对话框；
 * - 点击任意歌单直接进入全宽 `PlaylistDetailView`（可排序虚拟滚动大表格）。
 *
 * # 参数
 * - `activeTarget`：当前打开的歌单目标（`null` 表示歌单总览墙）
 * - `onSelectTarget`：切换目标回调
 * - `onEditTags`：打开内嵌标签编辑器回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function PlaylistsView({
  activeTarget,
  onSelectTarget,
  onEditTags,
  onNotify,
}: PlaylistsViewProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)

  const [filter, setFilter] = useState<PlaylistFilter>('all')
  const [createOpen, setCreateOpen] = useState(false)
  const [newName, setNewName] = useState('')
  const [newDesc, setNewDesc] = useState('')
  const [importOpen, setImportOpen] = useState(false)
  const [selectedRootId, setSelectedRootId] = useState<number | undefined>(
    undefined,
  )
  const [showMiscFolders, setShowMiscFolders] = useState(false)
  const [exportMenuFor, setExportMenuFor] = useState<string | null>(null)
  const [exportPathMode, setExportPathMode] =
    useState<ExportPathMode>('relative')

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
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(`✓ 已另存为静态歌单「${res.name}」（${res.count} 首）`)
    },
    onError: (err) => {
      onNotify(
        `另存快照失败：${err instanceof Error ? err.message : String(err)}`,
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

  const filteredCards = useMemo(() => {
    if (filter === 'all') return unifiedCards
    if (filter === 'folder') {
      return unifiedCards.filter((card) => card.kind === 'folder')
    }
    return unifiedCards.filter((card) => card.kind !== 'folder')
  }, [unifiedCards, filter])

  if (activeTarget) {
    return (
      <PlaylistDetailView
        target={activeTarget}
        onSelectTarget={onSelectTarget}
        onEditTags={onEditTags}
        onNotify={onNotify}
      />
    )
  }

  const handlePlayCard = async (card: UnifiedPlaylistCard) => {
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

  const isLoading = playlistsLoading || foldersLoading
  const customCount = unifiedCards.filter((c) => c.kind !== 'folder').length
  const folderCount = unifiedCards.filter((c) => c.kind === 'folder').length

  return (
    <section className="flex flex-1 flex-col overflow-hidden">
      {/* 极简工具栏：仅放筛选胶囊与新建/导入按钮，平时不常驻表单 */}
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

        <div className="flex items-center gap-2">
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

      {/* 单一歌单卡片墙（不再拆分区） */}
      <div className="flex-1 overflow-y-auto p-4">
        {isLoading ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载歌单…
          </div>
        ) : filteredCards.length === 0 ? (
          <div
            className="py-16 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            当前筛选下暂无歌单，可点击右上角「新建歌单」或「导入歌单」。
          </div>
        ) : (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(240px,1fr))] gap-3.5">
            {filteredCards.map((card) => {
              const stored = card.stored
              const exportOpen = stored != null && exportMenuFor === stored.name
              return (
                <div
                  key={card.key}
                  className="relative flex flex-col justify-between gap-3 rounded-[10px] border p-3.5 transition hover:border-[var(--border-strong)]"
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
                    <div
                      className="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg text-white"
                      style={{ background: coverFallbackGradient(card.name) }}
                    >
                      {card.kind === 'folder' ? (
                        <Folder className="h-5 w-5 opacity-90" />
                      ) : card.kind === 'smart' ? (
                        <Sparkles className="h-5 w-5 opacity-90" />
                      ) : (
                        <ListMusic className="h-5 w-5 opacity-90" />
                      )}
                    </div>
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-[13.5px] font-semibold">
                        {card.name}
                      </div>
                      <div
                        className="mt-0.5 flex items-center gap-1.5 truncate text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        <span className="font-mono-num shrink-0">
                          {card.count} 首
                        </span>
                        <span className="opacity-45">·</span>
                        <span className="truncate">{card.subtitle}</span>
                      </div>
                    </div>
                  </button>

                  <div className="flex items-center justify-between pt-0.5">
                    <span
                      className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
                      style={{
                        background:
                          card.kind === 'folder'
                            ? 'var(--accent-soft)'
                            : 'var(--bg-elevated)',
                        color:
                          card.kind === 'folder'
                            ? 'var(--accent-primary)'
                            : 'var(--text-muted)',
                      }}
                    >
                      {card.kind === 'folder' ? (
                        <>
                          <FolderOpen className="h-2.5 w-2.5" />
                          <span>文件夹</span>
                        </>
                      ) : card.kind === 'smart' ? (
                        <>
                          <Sparkles className="h-2.5 w-2.5" />
                          <span>智能</span>
                        </>
                      ) : (
                        <span>静态</span>
                      )}
                    </span>

                    <div className="flex items-center gap-1">
                      {stored &&
                        (stored.kind === 'folder' ||
                          stored.kind === 'smart') && (
                          <button
                            type="button"
                            disabled={snapshotMutation.isPending}
                            onClick={() => snapshotMutation.mutate(stored.name)}
                            title="另存为可自由编辑的静态歌单"
                            aria-label={`将 ${card.name} 另存为静态歌单`}
                            className="rounded border p-1.5 hover:bg-[var(--bg-hover)]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-secondary)',
                            }}
                          >
                            <Copy className="h-3.5 w-3.5" />
                          </button>
                        )}

                      {stored && (
                        <div className="relative">
                          <button
                            type="button"
                            onClick={() =>
                              setExportMenuFor(exportOpen ? null : stored.name)
                            }
                            title="导出歌单（M3U8 / JSON / PLS / XSPF / CSV）"
                            aria-label={`导出 ${card.name}`}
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
                                        stored.name,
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
                      )}

                      {stored &&
                        (stored.kind === 'static' ||
                          stored.kind === 'folder') && (
                          <button
                            type="button"
                            disabled={deleteMutation.isPending}
                            onClick={() => deleteMutation.mutate(stored.name)}
                            title="删除歌单（不会删除磁盘上的音频文件）"
                            aria-label={`删除 ${card.name}`}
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
                        onClick={() => void handlePlayCard(card)}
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

      {/* 居中新建歌单弹窗（平时隐藏，点击「新建歌单」才出现） */}
      {createOpen && (
        <div className="fixed inset-0 z-[65] flex items-center justify-center p-4">
          <button
            type="button"
            aria-label="关闭新建歌单弹窗"
            onClick={() => setCreateOpen(false)}
            className="fixed inset-0 bg-black/40 backdrop-blur-xs"
          />
          <form
            role="dialog"
            aria-label="新建歌单"
            onSubmit={(e) => {
              e.preventDefault()
              if (newName.trim()) createMutation.mutate()
            }}
            className="relative z-10 w-[420px] max-w-full overflow-hidden rounded-[14px] border"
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
        </div>
      )}

      <PlaylistImportModal
        open={importOpen}
        onClose={() => setImportOpen(false)}
        onNotify={onNotify}
      />
    </section>
  )
}
