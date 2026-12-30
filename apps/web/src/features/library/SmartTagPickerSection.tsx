import { ChevronDown, ChevronRight, Search, X } from 'lucide-react'
import { type RefObject, useMemo } from 'react'
import type {
  TagFilterMode,
  TagHierarchyGroup,
  TagSummary,
} from './smartQueryBuilder'

interface SmartTagPickerSectionProps {
  tagDict: TagSummary[]
  tagStates: Record<string, TagFilterMode>
  hierarchyGroups: TagHierarchyGroup[]
  tagSearch: string
  onTagSearchChange: (value: string) => void
  tagSuggestOpen: boolean
  onTagSuggestOpenChange: (open: boolean) => void
  tagBrowseTab: 'top' | 'tree'
  onTagBrowseTabChange: (tab: 'top' | 'tree') => void
  openGroups: Record<string, boolean>
  onToggleGroup: (groupName: string) => void
  tagBoxRef: RefObject<HTMLDivElement | null>
  onCycleTag: (tagName: string) => void
  onSetTagMode: (tagName: string, mode: TagFilterMode) => void
  onRemoveTag: (tagName: string) => void
}

/**
 * 智能拉歌单构造器左栏第 1 区：高扩展标签筛选（已选置顶 + 搜索联想 + 常用 Top / 层级分组树）。
 */
export function SmartTagPickerSection({
  tagDict,
  tagStates,
  hierarchyGroups,
  tagSearch,
  onTagSearchChange,
  tagSuggestOpen,
  onTagSuggestOpenChange,
  tagBrowseTab,
  onTagBrowseTabChange,
  openGroups,
  onToggleGroup,
  tagBoxRef,
  onCycleTag,
  onSetTagMode,
  onRemoveTag,
}: SmartTagPickerSectionProps) {
  const tagSuggestions = useMemo(() => {
    const q = tagSearch.trim().toLowerCase()
    if (!q) return tagDict.slice(0, 8)
    return tagDict.filter((t) => t.normalized_name.includes(q)).slice(0, 10)
  }, [tagDict, tagSearch])

  const selectedTagEntries = Object.entries(tagStates)

  return (
    /* 1. 高扩展标签筛选（已选置顶 + 搜索联想 + 常用Top/层级树） */
    <div
      className="space-y-2.5 rounded-xl border p-3.5"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="text-xs font-semibold">
          1. 自定义标签
          <span
            className="ml-1.5 font-normal text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            已选置顶，支持层级前缀匹配
          </span>
        </div>
        <div
          className="inline-flex rounded-md border p-0.5 text-[11px]"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <button
            type="button"
            onClick={() => onTagBrowseTabChange('top')}
            className="rounded px-2 py-0.5 transition"
            style={{
              background:
                tagBrowseTab === 'top' ? 'var(--bg-surface)' : 'transparent',
              color:
                tagBrowseTab === 'top'
                  ? 'var(--text-primary)'
                  : 'var(--text-muted)',
              fontWeight: tagBrowseTab === 'top' ? 600 : 400,
            }}
          >
            常用 Top
          </button>
          <button
            type="button"
            onClick={() => onTagBrowseTabChange('tree')}
            className="rounded px-2 py-0.5 transition"
            style={{
              background:
                tagBrowseTab === 'tree' ? 'var(--bg-surface)' : 'transparent',
              color:
                tagBrowseTab === 'tree'
                  ? 'var(--text-primary)'
                  : 'var(--text-muted)',
              fontWeight: tagBrowseTab === 'tree' ? 600 : 400,
            }}
          >
            层级分组树
          </button>
        </div>
      </div>

      {/* 已选标签置顶条 */}
      <div className="flex min-h-[26px] flex-wrap items-center gap-1.5">
        {selectedTagEntries.length === 0 ? (
          <span className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            尚未选择标签（搜索或点选下方标签加入，点击已选胶囊可切换包含/排除）
          </span>
        ) : (
          selectedTagEntries.map(([name, mode]) => (
            <span
              key={name}
              className="inline-flex items-center gap-1 rounded-full border px-2.5 py-0.5 text-xs font-medium"
              style={
                mode === 'include'
                  ? {
                      background: 'var(--signal-exclusive-soft)',
                      borderColor: 'var(--signal-exclusive)',
                      color: 'var(--signal-exclusive)',
                    }
                  : {
                      background: 'rgba(201, 59, 59, 0.11)',
                      borderColor: 'var(--signal-danger)',
                      color: 'var(--signal-danger)',
                    }
              }
            >
              <button
                type="button"
                onClick={() =>
                  onSetTagMode(name, mode === 'include' ? 'exclude' : 'include')
                }
                title="点击切换包含/排除"
                className="cursor-pointer"
              >
                {mode === 'include' ? '包含 +' : '排除 −'} {name}
              </button>
              <button
                type="button"
                aria-label={`移除标签 ${name}`}
                onClick={() => onRemoveTag(name)}
                className="ml-0.5 opacity-75 hover:opacity-100"
              >
                <X className="h-3 w-3" />
              </button>
            </span>
          ))
        )}
      </div>

      {/* 标签搜索联想框 */}
      <div ref={tagBoxRef} className="relative">
        <Search
          className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2"
          style={{ color: 'var(--text-muted)' }}
        />
        <input
          type="search"
          value={tagSearch}
          onFocus={() => onTagSuggestOpenChange(true)}
          onChange={(e) => {
            onTagSearchChange(e.target.value)
            onTagSuggestOpenChange(true)
          }}
          placeholder="搜索复用已有标签（如 Vtuber、日语、高燃）直接点 +包含 / −排除…"
          className="h-8 w-full rounded-lg border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
          style={{
            background: 'var(--bg-canvas)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
        {tagSuggestOpen && tagSearch.trim().length > 0 && (
          <div
            className="absolute right-0 left-0 z-30 mt-1 max-h-52 overflow-y-auto rounded-lg border shadow-lg"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
            }}
          >
            {tagSuggestions.length === 0 ? (
              <div className="flex items-center justify-between px-3 py-2 text-xs">
                <span style={{ color: 'var(--text-muted)' }}>
                  词典暂无「{tagSearch.trim()}」，可直接按名称筛选
                </span>
                <div className="flex gap-1">
                  <button
                    type="button"
                    onClick={() => onSetTagMode(tagSearch.trim(), 'include')}
                    className="rounded border px-2 py-0.5 text-[11px]"
                    style={{
                      borderColor: 'var(--signal-exclusive)',
                      color: 'var(--signal-exclusive)',
                    }}
                  >
                    + 包含
                  </button>
                  <button
                    type="button"
                    onClick={() => onSetTagMode(tagSearch.trim(), 'exclude')}
                    className="rounded border px-2 py-0.5 text-[11px]"
                    style={{
                      borderColor: 'var(--signal-danger)',
                      color: 'var(--signal-danger)',
                    }}
                  >
                    − 排除
                  </button>
                </div>
              </div>
            ) : (
              tagSuggestions.map((tag) => (
                <div
                  key={tag.id}
                  className="flex items-center justify-between border-b px-3 py-1.5 text-xs last:border-b-0 hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <div className="min-w-0 truncate">
                    <span className="font-medium">#{tag.name}</span>
                    <span
                      className="ml-1.5 text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      ({tag.song_count} 首)
                    </span>
                  </div>
                  <div className="flex shrink-0 gap-1">
                    <button
                      type="button"
                      onClick={() => onSetTagMode(tag.name, 'include')}
                      className="rounded border px-2 py-0.5 text-[11px] hover:bg-[var(--signal-exclusive-soft)]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--signal-exclusive)',
                      }}
                    >
                      + 包含
                    </button>
                    <button
                      type="button"
                      onClick={() => onSetTagMode(tag.name, 'exclude')}
                      className="rounded border px-2 py-0.5 text-[11px]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--signal-danger)',
                      }}
                    >
                      − 排除
                    </button>
                  </div>
                </div>
              ))
            )}
          </div>
        )}
      </div>

      {/* 紧凑可滚动标签浏览器（常用 Top 或 层级分组树） */}
      <div
        className="max-h-36 overflow-y-auto rounded-lg border p-2"
        style={{
          background: 'var(--bg-canvas)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {tagDict.length === 0 ? (
          <div
            className="py-3 text-center text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            曲库还没有自定义标签，可在歌曲信息抽屉或「标签词典」中创建。
          </div>
        ) : tagBrowseTab === 'top' ? (
          <div className="flex flex-wrap gap-1.5">
            {tagDict.slice(0, 24).map((t) => {
              const mode = tagStates[t.name]
              return (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => onCycleTag(t.name)}
                  className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition"
                  style={
                    mode === 'include'
                      ? {
                          background: 'var(--signal-exclusive-soft)',
                          borderColor: 'var(--signal-exclusive)',
                          color: 'var(--signal-exclusive)',
                          fontWeight: 600,
                        }
                      : mode === 'exclude'
                        ? {
                            background: 'rgba(201, 59, 59, 0.11)',
                            borderColor: 'var(--signal-danger)',
                            color: 'var(--signal-danger)',
                            textDecoration: 'line-through',
                          }
                        : {
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                            color: 'var(--text-secondary)',
                          }
                  }
                >
                  <span>
                    {mode === 'include'
                      ? '+ '
                      : mode === 'exclude'
                        ? '− '
                        : '#'}
                    {t.name}
                  </span>
                  <span className="text-[10px] opacity-65">{t.song_count}</span>
                </button>
              )
            })}
          </div>
        ) : (
          <div className="space-y-1">
            {hierarchyGroups.map((group) => {
              const expanded = openGroups[group.groupName] ?? false
              return (
                <div key={group.groupName}>
                  <button
                    type="button"
                    onClick={() => onToggleGroup(group.groupName)}
                    className="flex w-full items-center justify-between rounded px-1.5 py-1 text-left text-[11px] font-semibold hover:bg-[var(--bg-hover)]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    <span className="inline-flex items-center gap-1">
                      {expanded ? (
                        <ChevronDown className="h-3 w-3" />
                      ) : (
                        <ChevronRight className="h-3 w-3" />
                      )}
                      {group.groupName}
                    </span>
                    <span
                      className="font-normal"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {group.tags.length} 个标签
                    </span>
                  </button>
                  {expanded && (
                    <div className="flex flex-wrap gap-1.5 pt-1 pb-1.5 pl-4">
                      {group.tags.map((t) => {
                        const mode = tagStates[t.name]
                        return (
                          <button
                            key={t.id}
                            type="button"
                            onClick={() => onCycleTag(t.name)}
                            className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px]"
                            style={
                              mode === 'include'
                                ? {
                                    background: 'var(--signal-exclusive-soft)',
                                    borderColor: 'var(--signal-exclusive)',
                                    color: 'var(--signal-exclusive)',
                                    fontWeight: 600,
                                  }
                                : mode === 'exclude'
                                  ? {
                                      background: 'rgba(201, 59, 59, 0.11)',
                                      borderColor: 'var(--signal-danger)',
                                      color: 'var(--signal-danger)',
                                      textDecoration: 'line-through',
                                    }
                                  : {
                                      background: 'var(--bg-surface)',
                                      borderColor: 'var(--border-subtle)',
                                      color: 'var(--text-secondary)',
                                    }
                            }
                          >
                            <span>
                              {mode === 'include'
                                ? '+ '
                                : mode === 'exclude'
                                  ? '− '
                                  : '#'}
                              {t.name}
                            </span>
                            <span className="text-[10px] opacity-65">
                              {t.song_count}
                            </span>
                          </button>
                        )
                      })}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )}
      </div>
    </div>
  )
}
