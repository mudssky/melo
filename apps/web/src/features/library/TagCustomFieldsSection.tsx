import { Plus, Tag, Trash2, X } from 'lucide-react'
import type { CustomFieldDraft, TagDictItem } from './tagEditorPolicy'

interface TagCustomFieldsSectionProps {
  songTags: string[]
  tagDraft: string
  onTagDraftChange: (value: string) => void
  tagDict: TagDictItem[]
  onAddSongTag: (raw: string) => void
  onRemoveSongTag: (tag: string) => void
  customFields: CustomFieldDraft[]
  onUpdateCustomField: (
    id: number,
    patch: Partial<Pick<CustomFieldDraft, 'key' | 'value'>>,
  ) => void
  onRemoveCustomField: (id: number) => void
  newFieldKey: string
  onNewFieldKeyChange: (value: string) => void
  newFieldValue: string
  onNewFieldValueChange: (value: string) => void
  onAddCustomField: () => void
}

/**
 * 歌曲信息抽屉自定义标签（可搜索复用）与自定义 KV 灵活字段编辑区。
 */
export function TagCustomFieldsSection({
  songTags,
  tagDraft,
  onTagDraftChange,
  tagDict,
  onAddSongTag,
  onRemoveSongTag,
  customFields,
  onUpdateCustomField,
  onRemoveCustomField,
  newFieldKey,
  onNewFieldKeyChange,
  newFieldValue,
  onNewFieldValueChange,
  onAddCustomField,
}: TagCustomFieldsSectionProps) {
  const tagSuggestions = tagDict
    .filter((t) => {
      if (songTags.some((s) => s.toLowerCase() === t.name.toLowerCase())) {
        return false
      }
      const q = tagDraft.trim().toLowerCase()
      return !q || t.name.toLowerCase().includes(q)
    })
    .slice(0, 8)

  return (
    /* 自定义标签（可搜索复用）与自定义 KV 灵活字段 */
    <div
      className="space-y-2.5 rounded-md border p-2.5"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex items-center justify-between text-[11px] font-medium">
        <span className="inline-flex items-center gap-1">
          <Tag className="h-3 w-3" style={{ color: 'var(--accent-primary)' }} />
          自定义标签（回车添加，支持搜索复用已有标签）
        </span>
      </div>

      <div className="flex flex-wrap gap-1.5">
        {songTags.map((tg) => (
          <span
            key={tg}
            className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px]"
            style={{
              background: 'var(--accent-soft)',
              borderColor: 'var(--accent-primary)',
              color: 'var(--accent-primary)',
            }}
          >
            <span>#{tg}</span>
            <button
              type="button"
              aria-label={`移除标签 ${tg}`}
              onClick={() => onRemoveSongTag(tg)}
            >
              <X className="h-2.5 w-2.5" />
            </button>
          </span>
        ))}
      </div>

      <div className="flex gap-1.5">
        <input
          value={tagDraft}
          onChange={(e) => onTagDraftChange(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === 'Enter') {
              e.preventDefault()
              onAddSongTag(tagDraft)
            }
          }}
          placeholder="输入标签名（如 语言/日语、Vtuber/AZKi）…"
          className="h-7 flex-1 rounded border px-2 text-xs outline-none focus:border-[var(--accent-primary)]"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        />
        <button
          type="button"
          onClick={() => onAddSongTag(tagDraft)}
          disabled={!tagDraft.trim()}
          className="inline-flex h-7 items-center gap-1 rounded border px-2 text-[11px] disabled:opacity-45"
          style={{
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <Plus className="h-3 w-3" />
          <span>添加</span>
        </button>
      </div>

      {tagSuggestions.length > 0 && (
        <div className="flex flex-wrap gap-1">
          {tagSuggestions.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => onAddSongTag(t.name)}
              className="rounded-full border px-2 py-0.5 text-[10.5px] transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              +{t.name} ({t.song_count})
            </button>
          ))}
        </div>
      )}

      {/* 自定义 KV 灵活字段 */}
      <div
        className="space-y-1.5 border-t pt-2"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <div className="text-[10.5px]" style={{ color: 'var(--text-muted)' }}>
          自定义 KV 字段（如 vtubername / llgroupname / data_source）
        </div>
        {customFields.map((item) => (
          <div key={item.id} className="flex items-center gap-1.5">
            <input
              value={item.key}
              onChange={(e) =>
                onUpdateCustomField(item.id, { key: e.target.value })
              }
              className="h-7 w-28 rounded border px-2 font-mono text-[11px]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
              }}
            />
            <input
              value={item.value}
              onChange={(e) =>
                onUpdateCustomField(item.id, { value: e.target.value })
              }
              className="h-7 flex-1 rounded border px-2 text-xs"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
              }}
            />
            <button
              type="button"
              aria-label={`删除字段 ${item.key}`}
              onClick={() => onRemoveCustomField(item.id)}
              className="rounded p-1 hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--text-muted)' }}
            >
              <Trash2 className="h-3 w-3" />
            </button>
          </div>
        ))}
        <div className="flex items-center gap-1.5">
          <input
            value={newFieldKey}
            onChange={(e) => onNewFieldKeyChange(e.target.value)}
            placeholder="键名 (如 vtubername)"
            className="h-7 w-32 rounded border px-2 font-mono text-[11px]"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          />
          <input
            value={newFieldValue}
            onChange={(e) => onNewFieldValueChange(e.target.value)}
            placeholder="属性值 (如 AZKi)"
            className="h-7 flex-1 rounded border px-2 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          />
          <button
            type="button"
            disabled={!newFieldKey.trim() || !newFieldValue.trim()}
            onClick={onAddCustomField}
            className="h-7 rounded border px-2 text-[11px] disabled:opacity-45"
            style={{ borderColor: 'var(--border-subtle)' }}
          >
            + 字段
          </button>
        </div>
      </div>
    </div>
  )
}
