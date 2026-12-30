import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Copy,
  Play,
  RotateCcw,
  Save,
  Shuffle,
  SlidersHorizontal,
  Sparkles,
  Tag,
  X,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { ModalShell } from '../../components/MotionPrimitives'
import { usePlayerStore } from '../player/playerStore'
import { SmartConditionRulesSection } from './SmartConditionRulesSection'
import { SmartPlaylistPreviewPane } from './SmartPlaylistPreviewPane'
import { SmartTagPickerSection } from './SmartTagPickerSection'
import {
  type ConditionCatalogEntry,
  createRuleFromCatalogEntry,
  type EnrichedSongQueryResponse,
  enrichedToPlayable,
  SORT_OPTIONS,
} from './smartPlaylistCatalog'
import {
  type BuilderRule,
  buildSmartQueryDsl,
  type CustomFieldKeySummary,
  groupTagsByHierarchy,
  parseSmartQueryToBuilderState,
  type TagFilterMode,
  type TagSummary,
} from './smartQueryBuilder'

interface SmartPlaylistBuilderModalProps {
  open: boolean
  /** 可选初始 SmartQuery（用于编辑已有智能歌单或从搜索框带入）。 */
  initialQuery?: string
  /** 可选初始歌单名称。 */
  initialName?: string
  onClose: () => void
  onNotify: (msg: string) => void
  /** 可选回调：一键跳转到「标签词典管理」页签。 */
  onOpenTagManager?: () => void
}

/**
 * v2 融合精修版智能拉歌单 & 规则构造器弹窗：
 * - 左栏：已选标签置顶（点击切换包含/排除）、标签搜索联想 + 「常用 Top / 层级分组树」紧凑浏览（支撑 200+ 标签）、
 *   体感 BPM 档位（慢歌/中速/轻快/高燃 + 可折叠数值微调）、带搜索的分组式「＋ 添加筛选条件」菜单（含动态自定义字段）、
 *   自动同步 `SmartQuery` 与一键复制 CLI 命令；
 * - 右栏：实时调用 `/api/library/query` 展示命中统计（曲数 / 总时长 / 节奏体感）与可试听预览列表；
 * - 底栏：保存为动态智能歌单、随机拉起队列、立即拉歌播放临时队列。
 *
 * # 参数
 * - `open`：是否显示弹窗
 * - `initialQuery`：可选初始 SmartQuery 文本
 * - `initialName`：可选初始智能歌单名称
 * - `onClose`：关闭弹窗回调
 * - `onNotify`：通知回调
 * - `onOpenTagManager`：可选打开「标签词典管理」回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function SmartPlaylistBuilderModal({
  open,
  initialQuery = '',
  initialName = '',
  onClose,
  onNotify,
  onOpenTagManager,
}: SmartPlaylistBuilderModalProps) {
  const queryClient = useQueryClient()
  const playFromList = usePlayerStore((s) => s.playFromList)
  const nextRuleId = useRef(100)
  const condMenuRef = useRef<HTMLDivElement | null>(null)
  const tagBoxRef = useRef<HTMLDivElement | null>(null)

  const [tagStates, setTagStates] = useState<Record<string, TagFilterMode>>({})
  const [rules, setRules] = useState<BuilderRule[]>([])
  const [freeText, setFreeText] = useState('')
  const [playlistName, setPlaylistName] = useState(initialName)

  const [tagSearch, setTagSearch] = useState('')
  const [tagSuggestOpen, setTagSuggestOpen] = useState(false)
  const [tagBrowseTab, setTagBrowseTab] = useState<'top' | 'tree'>('top')
  const [openGroups, setOpenGroups] = useState<Record<string, boolean>>({})

  const [condMenuOpen, setCondMenuOpen] = useState(false)
  const [condSearch, setCondSearch] = useState('')
  const [sortOptionId, setSortOptionId] = useState<string>('default')

  useEffect(() => {
    if (!open) return
    const parsed = parseSmartQueryToBuilderState(initialQuery)
    setTagStates(parsed.tagStates)
    setRules(parsed.rules)
    setFreeText(parsed.freeText)
    setPlaylistName(initialName)
    setTagSearch('')
    setTagSuggestOpen(false)
    setCondMenuOpen(false)
    setCondSearch('')
  }, [open, initialQuery, initialName])

  useEffect(() => {
    if (!open) return
    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as Node
      if (condMenuRef.current && !condMenuRef.current.contains(target)) {
        setCondMenuOpen(false)
      }
      if (tagBoxRef.current && !tagBoxRef.current.contains(target)) {
        setTagSuggestOpen(false)
      }
    }
    document.addEventListener('mousedown', handleClickOutside)
    return () => document.removeEventListener('mousedown', handleClickOutside)
  }, [open])

  const { data: tagDict = [] } = useQuery<TagSummary[]>({
    queryKey: ['library', 'tags'],
    enabled: open,
    queryFn: async () => {
      const api = createApiClient()
      const res = await api.GET('/api/library/tags')
      return unwrapApiData(res).items ?? []
    },
    staleTime: 15_000,
  })

  const { data: customFieldKeys = [] } = useQuery<CustomFieldKeySummary[]>({
    queryKey: ['library', 'custom-field-keys'],
    enabled: open,
    queryFn: async () => {
      const api = createApiClient()
      const res = await api.GET('/api/library/custom-fields/keys')
      return unwrapApiData(res).items ?? []
    },
    staleTime: 30_000,
  })

  const dsl = useMemo(
    () => buildSmartQueryDsl({ tagStates, rules, freeText }),
    [tagStates, rules, freeText],
  )

  const activeSort =
    SORT_OPTIONS.find((s) => s.id === sortOptionId) ?? SORT_OPTIONS[0]

  const { data: preview, isFetching: previewFetching } =
    useQuery<EnrichedSongQueryResponse>({
      queryKey: [
        'library',
        'enriched-query',
        dsl,
        activeSort.sortBy,
        activeSort.sortOrder,
      ],
      enabled: open,
      queryFn: async () => {
        const api = createApiClient()
        const res = await api.GET('/api/library/query', {
          params: {
            query: {
              query: dsl || undefined,
              sort_by: activeSort.sortBy,
              sort_order: activeSort.sortOrder,
              limit: 80,
              offset: 0,
            },
          },
        })
        return unwrapApiData(res)
      },
      placeholderData: (prev) => prev,
    })

  const saveSmartMutation = useMutation({
    mutationFn: async () => {
      const cleanName = playlistName.trim()
      if (!cleanName) throw new Error('请输入智能歌单名称')
      if (!dsl.trim()) throw new Error('请先至少添加一个筛选条件再保存')
      const api = createApiClient()
      const res = await api.POST('/api/playlists/smart', {
        body: {
          name: cleanName,
          query: dsl,
          description: `智能规则：${dsl}`,
        },
      })
      return unwrapApiData(res)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(
        `✓ 已保存智能歌单「${res.name}」（当前命中 ${res.matched_count} 首）`,
      )
      onClose()
    },
    onError: (err) => {
      onNotify(err instanceof Error ? err.message : '保存智能歌单失败')
    },
  })

  const hierarchyGroups = useMemo(
    () => groupTagsByHierarchy(tagDict),
    [tagDict],
  )

  const cycleTag = (tagName: string) => {
    setTagStates((prev) => {
      const next = { ...prev }
      const cur = next[tagName]
      if (!cur) next[tagName] = 'include'
      else if (cur === 'include') next[tagName] = 'exclude'
      else delete next[tagName]
      return next
    })
  }

  const setTagMode = (tagName: string, mode: TagFilterMode) => {
    setTagStates((prev) => ({ ...prev, [tagName]: mode }))
    setTagSearch('')
    setTagSuggestOpen(false)
  }

  const removeTag = (tagName: string) => {
    setTagStates((prev) => {
      const next = { ...prev }
      delete next[tagName]
      return next
    })
  }

  const toggleGroup = (groupName: string) => {
    setOpenGroups((prev) => ({
      ...prev,
      [groupName]: !(prev[groupName] ?? false),
    }))
  }

  const addCondition = (entry: ConditionCatalogEntry) => {
    const nextRule = createRuleFromCatalogEntry(entry, nextRuleId.current++)
    setRules((prev) => [...prev, nextRule])
    setCondMenuOpen(false)
    setCondSearch('')
  }

  const updateRule = (id: number, updater: (r: BuilderRule) => BuilderRule) => {
    setRules((prev) => prev.map((r) => (r.id === id ? updater(r) : r)))
  }

  const removeRule = (id: number) => {
    setRules((prev) => prev.filter((r) => r.id !== id))
  }

  const applyQuickPreset = (
    preset: 'high-bpm' | 'lossless-fav' | 'slow-night' | 'clear',
  ) => {
    if (preset === 'clear') {
      setTagStates({})
      setRules([])
      setFreeText('')
      return
    }
    if (preset === 'high-bpm') {
      setRules([
        {
          id: nextRuleId.current++,
          type: 'bpm',
          preset: 'fast',
          min: 156,
          max: 300,
          customRange: false,
        },
        { id: nextRuleId.current++, type: 'rating', minStars: 4 },
      ])
      if (!playlistName.trim()) setPlaylistName('高燃精选')
    } else if (preset === 'lossless-fav') {
      setRules([
        { id: nextRuleId.current++, type: 'format', value: 'flac' },
        { id: nextRuleId.current++, type: 'favorite', value: true },
      ])
      if (!playlistName.trim()) setPlaylistName('无损红心精选')
    } else if (preset === 'slow-night') {
      setRules([
        {
          id: nextRuleId.current++,
          type: 'bpm',
          preset: 'slow',
          min: 0,
          max: 94,
          customRange: false,
        },
      ])
      if (!playlistName.trim()) setPlaylistName('深夜慢歌')
    }
  }

  const handleCopyCli = async () => {
    const cmd = dsl
      ? `melo library ls "${dsl.replace(/"/g, '\\"')}"`
      : 'melo library ls'
    try {
      await navigator.clipboard.writeText(cmd)
      onNotify(`已复制 CLI 命令：${cmd}`)
    } catch {
      onNotify(`CLI 命令：${cmd}`)
    }
  }

  const handlePlayPreviewItem = (idx: number) => {
    if (!preview) return
    const list = preview.items.map(enrichedToPlayable)
    playFromList(list, idx, playlistName.trim() || '实时拉歌预览')
  }

  const handleInstantPlay = async (shuffle: boolean) => {
    const total = preview?.total ?? 0
    if (total === 0) {
      onNotify('当前筛选条件下暂无可播放曲目')
      return
    }
    try {
      let tracks = preview?.items ?? []
      if (total > tracks.length) {
        const api = createApiClient()
        const full = unwrapApiData(
          await api.GET('/api/library/query', {
            params: {
              query: {
                query: dsl || undefined,
                sort_by: activeSort.sortBy,
                sort_order: activeSort.sortOrder,
                limit: 500,
                offset: 0,
              },
            },
          }),
        )
        tracks = full.items
      }
      const playable = tracks.map(enrichedToPlayable)
      if (shuffle) {
        for (let i = playable.length - 1; i > 0; i--) {
          const j = Math.floor(Math.random() * (i + 1))
          const tmp = playable[i]
          playable[i] = playable[j]
          playable[j] = tmp
        }
      }
      const label =
        playlistName.trim() || (dsl ? `实时拉歌 · ${dsl}` : '全部曲库')
      playFromList(playable, 0, label)
      onNotify(`▶ 已${shuffle ? '随机' : ''}拉起 ${playable.length} 首曲目队列`)
      onClose()
    } catch (err) {
      onNotify(err instanceof Error ? err.message : '拉起播放队列失败')
    }
  }

  return (
    <ModalShell
      open={open}
      onClose={onClose}
      ariaLabel="智能拉歌单与规则构造器"
      backdropAriaLabel="关闭智能拉歌构造器"
      zIndexClassName="z-50"
      panelClassName="flex max-h-[88vh] w-full max-w-5xl flex-col overflow-hidden rounded-2xl border shadow-2xl"
      panelStyle={{ background: 'var(--bg-canvas)' }}
    >
      {/* 顶栏 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-b px-5 py-3"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="min-w-0">
          <div className="flex items-center gap-2">
            <Sparkles
              className="h-4 w-4 shrink-0"
              style={{ color: 'var(--accent-primary)' }}
            />
            <h2
              className="text-sm font-semibold"
              style={{ color: 'var(--text-primary)' }}
            >
              智能拉歌单与条件构造器
            </h2>
            {onOpenTagManager && (
              <button
                type="button"
                onClick={onOpenTagManager}
                className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px] transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Tag className="h-3 w-3" />
                <span>管理标签词典</span>
              </button>
            )}
          </div>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            可视化点选条件即时看命中，零语法记忆一键播临时队列或保存为活歌单
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-1.5">
          <button
            type="button"
            onClick={() => applyQuickPreset('high-bpm')}
            className="rounded-full border px-2.5 py-1 text-xs transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            高燃高分
          </button>
          <button
            type="button"
            onClick={() => applyQuickPreset('slow-night')}
            className="rounded-full border px-2.5 py-1 text-xs transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            深夜慢歌
          </button>
          <button
            type="button"
            onClick={() => applyQuickPreset('lossless-fav')}
            className="rounded-full border px-2.5 py-1 text-xs transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            无损红心
          </button>
          <button
            type="button"
            onClick={() => applyQuickPreset('clear')}
            className="inline-flex items-center gap-1 rounded-full border px-2.5 py-1 text-xs transition hover:bg-[var(--bg-hover)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
            }}
          >
            <RotateCcw className="h-3 w-3" />
            <span>清空</span>
          </button>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭窗口"
            className="ml-1 inline-flex h-8 w-8 items-center justify-center rounded-md border transition hover:bg-[var(--bg-hover)]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <X className="h-4 w-4" />
          </button>
        </div>
      </div>

      {/* 双栏主体 */}
      <div className="grid min-h-0 flex-1 grid-cols-1 overflow-y-auto lg:grid-cols-[1.12fr_0.95fr] lg:overflow-hidden">
        {/* 左栏：高扩展条件构造器 */}
        <div
          className="flex flex-col gap-3.5 border-b p-4 lg:overflow-y-auto lg:border-r lg:border-b-0"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <SmartTagPickerSection
            tagDict={tagDict}
            tagStates={tagStates}
            hierarchyGroups={hierarchyGroups}
            tagSearch={tagSearch}
            onTagSearchChange={setTagSearch}
            tagSuggestOpen={tagSuggestOpen}
            onTagSuggestOpenChange={setTagSuggestOpen}
            tagBrowseTab={tagBrowseTab}
            onTagBrowseTabChange={setTagBrowseTab}
            openGroups={openGroups}
            onToggleGroup={toggleGroup}
            tagBoxRef={tagBoxRef}
            onCycleTag={cycleTag}
            onSetTagMode={setTagMode}
            onRemoveTag={removeTag}
          />

          <SmartConditionRulesSection
            rules={rules}
            customFieldKeys={customFieldKeys}
            condMenuOpen={condMenuOpen}
            onToggleCondMenu={() => setCondMenuOpen((v) => !v)}
            condSearch={condSearch}
            onCondSearchChange={setCondSearch}
            condMenuRef={condMenuRef}
            onAddCondition={addCondition}
            onUpdateRule={updateRule}
            onRemoveRule={removeRule}
          />

          {/* 3. 自动同步 SmartQuery 与复制给 CLI */}
          <div
            className="rounded-xl border p-3 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="mb-1 flex items-center justify-between gap-2">
              <span
                className="inline-flex items-center gap-1 text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                <SlidersHorizontal className="h-3 w-3" />
                自动同步 SmartQuery（与 CLI `melo library ls` 完全互通）
              </span>
              <button
                type="button"
                onClick={handleCopyCli}
                className="inline-flex items-center gap-1 text-[11px] font-medium hover:underline"
                style={{ color: 'var(--accent-primary)' }}
              >
                <Copy className="h-3 w-3" />
                <span>复制给 CLI</span>
              </button>
            </div>
            <div
              className="break-all font-mono text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              {dsl || '(全部曲库)'}
            </div>
          </div>
        </div>

        <SmartPlaylistPreviewPane
          preview={preview}
          previewFetching={previewFetching}
          sortOptionId={sortOptionId}
          onSortOptionIdChange={setSortOptionId}
          onPlayPreviewItem={handlePlayPreviewItem}
        />
      </div>

      {/* 底栏：保存为动态智能歌单 + 实时拉歌播放 */}
      <div
        className="flex shrink-0 flex-wrap items-center justify-between gap-3 border-t px-5 py-3"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex flex-wrap items-center gap-2">
          <input
            type="text"
            aria-label="智能歌单名称"
            value={playlistName}
            onChange={(e) => setPlaylistName(e.target.value)}
            placeholder="输入智能歌单名称…"
            className="h-8 w-48 rounded-lg border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <button
            type="button"
            disabled={
              saveSmartMutation.isPending || !playlistName.trim() || !dsl.trim()
            }
            onClick={() => saveSmartMutation.mutate()}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-45"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-strong)',
              color: 'var(--text-primary)',
            }}
          >
            <Save className="h-3.5 w-3.5" />
            <span>
              {saveSmartMutation.isPending ? '保存中…' : '保存为智能歌单'}
            </span>
          </button>
        </div>

        <div className="flex items-center gap-2">
          <button
            type="button"
            disabled={(preview?.total ?? 0) === 0}
            onClick={() => void handleInstantPlay(true)}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg border px-3 text-xs font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-45"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-strong)',
              color: 'var(--text-primary)',
            }}
          >
            <Shuffle className="h-3.5 w-3.5" />
            <span>随机拉起队列</span>
          </button>
          <button
            type="button"
            disabled={(preview?.total ?? 0) === 0}
            onClick={() => void handleInstantPlay(false)}
            className="inline-flex h-8 items-center gap-1.5 rounded-lg px-3.5 text-xs font-semibold text-white transition disabled:opacity-45"
            style={{ background: 'var(--accent-primary)' }}
          >
            <Play className="h-3.5 w-3.5" />
            <span>立即拉歌播放（{preview?.total ?? 0}）</span>
          </button>
        </div>
      </div>
    </ModalShell>
  )
}
