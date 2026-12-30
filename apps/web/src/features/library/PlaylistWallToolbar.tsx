import {
  ArrowDown,
  ArrowUp,
  Clock,
  Eye,
  EyeOff,
  LayoutGrid,
  LayoutList,
  Plus,
  Search,
  Sparkles,
  Upload,
  X,
} from 'lucide-react'
import type { LibraryFolderRootSummary } from '../../api/client'
import { MotionTabIndicator } from '../../components/MotionPrimitives'
import type {
  PlaylistWallFilter,
  PlaylistWallSort,
  PlaylistWallSortOrder,
  PlaylistWallViewMode,
} from './playlistWallLayout'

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

interface PlaylistWallToolbarProps {
  totalCount: number
  customCount: number
  folderCount: number
  filter: PlaylistWallFilter
  onChangeFilter: (next: PlaylistWallFilter) => void
  roots: readonly LibraryFolderRootSummary[]
  activeRootId: number | undefined
  onChangeRootId: (next: number | undefined) => void
  searchInput: string
  onChangeSearchInput: (value: string) => void
  sort: PlaylistWallSort
  sortOrder: PlaylistWallSortOrder
  onSelectSort: (next: PlaylistWallSort) => void
  onToggleColumnSort: (column: PlaylistWallSort) => void
  viewMode: PlaylistWallViewMode
  onSelectViewMode: (next: PlaylistWallViewMode) => void
  miscCount: number
  showMiscFolders: boolean
  onToggleMiscFolders: () => void
  onOpenSmartBuilder: () => void
  onOpenImport: () => void
  onOpenCreate: () => void
  showListHeader: boolean
}

/**
 * 歌单总览墙顶栏与紧凑列表表头：
 * - 左侧提供类型筛选胶囊与多曲库根目录选择器；
 * - 右侧提供歌单搜索、排序、视图切换（卡片墙/列表）、杂项目录显隐及智能拉歌/导入/新建入口；
 * - 当处于紧凑详情列表视图且有可见曲目时，同步渲染可点击切换升降序的列表表头。
 */
export function PlaylistWallToolbar({
  totalCount,
  customCount,
  folderCount,
  filter,
  onChangeFilter,
  roots,
  activeRootId,
  onChangeRootId,
  searchInput,
  onChangeSearchInput,
  sort,
  sortOrder,
  onSelectSort,
  onToggleColumnSort,
  viewMode,
  onSelectViewMode,
  miscCount,
  showMiscFolders,
  onToggleMiscFolders,
  onOpenSmartBuilder,
  onOpenImport,
  onOpenCreate,
  showListHeader,
}: PlaylistWallToolbarProps) {
  return (
    <>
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
              ['all', `全部 (${totalCount})`],
              ['custom', `自建与导入 (${customCount})`],
              ['folder', `文件夹 (${folderCount})`],
            ] as const
          ).map(([key, label]) => (
            <button
              key={key}
              type="button"
              onClick={() => onChangeFilter(key)}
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
                onChangeRootId(Number.isFinite(next) ? next : undefined)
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
              onChange={(e) => onChangeSearchInput(e.target.value)}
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
                onClick={() => onChangeSearchInput('')}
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
            onChange={(e) => onSelectSort(e.target.value as PlaylistWallSort)}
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
                  onClick={() => onSelectViewMode(opt.id)}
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
              onClick={onToggleMiscFolders}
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
            onClick={onOpenSmartBuilder}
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
            onClick={onOpenImport}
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
            onClick={onOpenCreate}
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
      {showListHeader && (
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
            onClick={() => onToggleColumnSort('name')}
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
            onClick={() => onToggleColumnSort('count')}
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
            onClick={() => onToggleColumnSort('recent')}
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
    </>
  )
}
