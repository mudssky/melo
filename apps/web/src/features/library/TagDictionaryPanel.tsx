import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Check,
  GitMerge,
  Pencil,
  Plus,
  Search,
  Tag,
  Trash2,
  X,
} from 'lucide-react'
import { useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'

type TagSummary = components['schemas']['TagSummary']

interface TagDictionaryPanelProps {
  onNotify: (msg: string) => void
}

const PRESET_COLORS = [
  '#b57420',
  '#0f8a64',
  '#2563eb',
  '#9333ea',
  '#e11d48',
  '#0891b2',
]

/**
 * 曲库可搜索复用标签词典管理面板：
 * - 查看全部自定义标签（含层级标签如 `Vtuber/AZKi`）及曲目引用计数；
 * - 支持新建、改色、重命名、无损合并同义标签（迁入全部曲目并移除源标签）与删除。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TagDictionaryPanel({ onNotify }: TagDictionaryPanelProps) {
  const queryClient = useQueryClient()
  const [search, setSearch] = useState('')
  const [newName, setNewName] = useState('')
  const [newColor, setNewColor] = useState(PRESET_COLORS[0])

  const [editingId, setEditingId] = useState<number | null>(null)
  const [editingName, setEditingName] = useState('')
  const [mergeSource, setMergeSource] = useState<TagSummary | null>(null)
  const [mergeTargetId, setMergeTargetId] = useState<string>('')

  const { data: tags = [], isLoading } = useQuery<TagSummary[]>({
    queryKey: ['library', 'tags', search.trim()],
    queryFn: async () => {
      const api = createApiClient()
      const res = await api.GET('/api/library/tags', {
        params: {
          query: { q: search.trim() || undefined },
        },
      })
      return unwrapApiData(res).items ?? []
    },
  })

  const refreshTags = () => {
    void queryClient.invalidateQueries({ queryKey: ['library', 'tags'] })
    void queryClient.invalidateQueries({
      queryKey: ['library', 'enriched-query'],
    })
  }

  const createMutation = useMutation({
    mutationFn: async () => {
      const clean = newName.trim()
      if (!clean) throw new Error('请输入标签名称')
      const api = createApiClient()
      const res = await api.POST('/api/library/tags', {
        body: { name: clean, color: newColor },
      })
      return unwrapApiData(res)
    },
    onSuccess: (tag) => {
      setNewName('')
      refreshTags()
      onNotify(`✓ 已创建标签 #${tag.name}`)
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '创建标签失败')
    },
  })

  const renameMutation = useMutation({
    mutationFn: async (input: { id: number; name: string }) => {
      const api = createApiClient()
      const res = await api.PATCH('/api/library/tags/{id}', {
        params: { path: { id: input.id } },
        body: { name: input.name.trim() },
      })
      return unwrapApiData(res)
    },
    onSuccess: (tag) => {
      setEditingId(null)
      refreshTags()
      onNotify(`✓ 已重命名为 #${tag.name}`)
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '重命名失败')
    },
  })

  const mergeMutation = useMutation({
    mutationFn: async (input: { sourceId: number; targetId: number }) => {
      const api = createApiClient()
      const res = await api.POST('/api/library/tags/merge', {
        body: {
          source_tag_id: input.sourceId,
          target_tag_id: input.targetId,
        },
      })
      return unwrapApiData(res)
    },
    onSuccess: (res) => {
      setMergeSource(null)
      setMergeTargetId('')
      refreshTags()
      onNotify(
        `✓ 已无损合并进 #${res.target.name}（迁移 ${res.affected_songs} 条关联）`,
      )
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '合并标签失败')
    },
  })

  const deleteMutation = useMutation({
    mutationFn: async (tag: TagSummary) => {
      const api = createApiClient()
      const res = await api.DELETE('/api/library/tags/{id}', {
        params: { path: { id: tag.id } },
      })
      unwrapApiData(res)
      return tag
    },
    onSuccess: (tag) => {
      refreshTags()
      onNotify(`已删除标签 #${tag.name}（不影响歌曲文件）`)
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '删除标签失败')
    },
  })

  return (
    <div className="space-y-4">
      {/* 顶部新建与搜索 */}
      <div
        className="space-y-3 rounded-xl border p-4"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex items-center gap-1.5 text-xs font-medium">
          <Tag className="h-4 w-4" style={{ color: 'var(--accent-primary)' }} />
          <span>自定义标签词典（支持 `/` 层级标签、搜索复用与同义合并）</span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            value={newName}
            onChange={(e) => setNewName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && newName.trim()) {
                createMutation.mutate()
              }
            }}
            placeholder="新建标签（支持层级如 Vtuber/AZKi、语言/日语）…"
            className="h-8 min-w-[220px] flex-1 rounded-lg border px-3 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          />
          <div className="flex items-center gap-1">
            {PRESET_COLORS.map((color) => (
              <button
                key={color}
                type="button"
                aria-label={`选择颜色 ${color}`}
                onClick={() => setNewColor(color)}
                className="h-5 w-5 rounded-full border-2 transition"
                style={{
                  background: color,
                  borderColor:
                    newColor === color ? 'var(--text-primary)' : 'transparent',
                }}
              />
            ))}
          </div>
          <button
            type="button"
            disabled={!newName.trim() || createMutation.isPending}
            onClick={() => createMutation.mutate()}
            className="inline-flex h-8 items-center gap-1 rounded-lg px-3 text-xs font-medium text-white disabled:opacity-45"
            style={{ background: 'var(--accent-primary)' }}
          >
            <Plus className="h-3.5 w-3.5" />
            <span>创建标签</span>
          </button>
        </div>

        <div className="relative">
          <Search
            className="pointer-events-none absolute top-1/2 left-2.5 h-3.5 w-3.5 -translate-y-1/2"
            style={{ color: 'var(--text-muted)' }}
          />
          <input
            type="search"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
            placeholder="搜索已有标签…"
            className="h-8 w-full rounded-lg border pr-3 pl-8 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          />
        </div>
      </div>

      {/* 合并同义标签条 */}
      {mergeSource && (
        <div
          className="flex flex-wrap items-center justify-between gap-2 rounded-xl border p-3 text-xs"
          style={{
            background: 'var(--accent-soft)',
            borderColor: 'var(--accent-primary)',
          }}
        >
          <div>
            将 <strong>#{mergeSource.name}</strong>（{mergeSource.song_count}{' '}
            首）无损合并进：
          </div>
          <div className="flex items-center gap-2">
            <select
              aria-label="合并目标标签"
              value={mergeTargetId}
              onChange={(e) => setMergeTargetId(e.target.value)}
              className="h-7 rounded border px-2 text-xs"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <option value="">选择保留的目标标签…</option>
              {tags
                .filter((t) => t.id !== mergeSource.id)
                .map((t) => (
                  <option key={t.id} value={String(t.id)}>
                    #{t.name} ({t.song_count})
                  </option>
                ))}
            </select>
            <button
              type="button"
              disabled={!mergeTargetId || mergeMutation.isPending}
              onClick={() =>
                mergeMutation.mutate({
                  sourceId: mergeSource.id,
                  targetId: Number(mergeTargetId),
                })
              }
              className="h-7 rounded px-2.5 text-xs font-medium text-white disabled:opacity-45"
              style={{ background: 'var(--accent-primary)' }}
            >
              确认合并
            </button>
            <button
              type="button"
              onClick={() => setMergeSource(null)}
              className="h-7 rounded border px-2 text-xs"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              取消
            </button>
          </div>
        </div>
      )}

      {/* 标签列表 */}
      <div
        className="divide-y rounded-xl border"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {isLoading ? (
          <div
            className="p-6 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            正在加载标签词典…
          </div>
        ) : tags.length === 0 ? (
          <div
            className="p-6 text-center text-xs"
            style={{ color: 'var(--text-muted)' }}
          >
            暂无匹配的自定义标签。
          </div>
        ) : (
          tags.map((tag) => (
            <div
              key={tag.id}
              className="flex flex-wrap items-center justify-between gap-2 px-3.5 py-2.5 text-xs"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <div className="flex min-w-0 items-center gap-2">
                <span
                  className="h-2.5 w-2.5 shrink-0 rounded-full"
                  style={{
                    background: tag.color || 'var(--accent-primary)',
                  }}
                />
                {editingId === tag.id ? (
                  <div className="flex items-center gap-1.5">
                    <input
                      type="text"
                      value={editingName}
                      onChange={(e) => setEditingName(e.target.value)}
                      className="h-7 rounded border px-2 text-xs"
                      style={{
                        background: 'var(--bg-canvas)',
                        borderColor: 'var(--accent-primary)',
                      }}
                    />
                    <button
                      type="button"
                      onClick={() =>
                        renameMutation.mutate({
                          id: tag.id,
                          name: editingName,
                        })
                      }
                      className="rounded p-1 hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--signal-exclusive)' }}
                    >
                      <Check className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      onClick={() => setEditingId(null)}
                      className="rounded p-1 hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <X className="h-3.5 w-3.5" />
                    </button>
                  </div>
                ) : (
                  <span className="truncate font-medium">#{tag.name}</span>
                )}
                <span
                  className="rounded-full px-2 py-0.5 text-[11px]"
                  style={{
                    background: 'var(--bg-canvas)',
                    color: 'var(--text-muted)',
                  }}
                >
                  {tag.song_count} 首
                </span>
              </div>

              <div className="flex items-center gap-1">
                <button
                  type="button"
                  title="重命名"
                  onClick={() => {
                    setEditingId(tag.id)
                    setEditingName(tag.name)
                  }}
                  className="rounded p-1.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <Pencil className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  title="合并到其他标签"
                  onClick={() => {
                    setMergeSource(tag)
                    setMergeTargetId('')
                  }}
                  className="rounded p-1.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  <GitMerge className="h-3.5 w-3.5" />
                </button>
                <button
                  type="button"
                  title="删除标签"
                  onClick={() => deleteMutation.mutate(tag)}
                  className="rounded p-1.5 hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--signal-danger)' }}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                </button>
              </div>
            </div>
          ))
        )}
      </div>
    </div>
  )
}
