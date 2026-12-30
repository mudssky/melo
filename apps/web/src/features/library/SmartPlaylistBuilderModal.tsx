import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  ChevronDown,
  ChevronRight,
  Copy,
  Play,
  Plus,
  RotateCcw,
  Save,
  Search,
  Shuffle,
  SlidersHorizontal,
  Sparkles,
  Tag,
  X,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'
import { ModalShell } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'
import {
  BPM_FEEL_PRESETS,
  type BuilderRule,
  buildSmartQueryDsl,
  type CustomFieldKeySummary,
  describeBpmFeel,
  groupTagsByHierarchy,
  parseSmartQueryToBuilderState,
  type TagFilterMode,
  type TagSummary,
} from './smartQueryBuilder'

type EnrichedSongItem = components['schemas']['EnrichedSongItem']
type EnrichedSongQueryResponse =
  components['schemas']['EnrichedSongQueryResponse']
type TrackSortBy = components['schemas']['TrackSortBy']
type SortOrder = components['schemas']['SortOrder']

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

interface ConditionCatalogEntry {
  cat: '听感与评价' | '标准音乐属性' | '自定义字段（自动发现）'
  type: BuilderRule['type']
  fieldKey?: string
  label: string
  hint: string
  suggestions?: string[]
}

const STATIC_CONDITION_CATALOG: readonly ConditionCatalogEntry[] = [
  {
    cat: '听感与评价',
    type: 'bpm',
    label: 'BPM 节奏体感',
    hint: '慢歌 / 中速 / 高燃',
  },
  {
    cat: '听感与评价',
    type: 'rating',
    label: '最低星级评分',
    hint: 'rating>=4.0',
  },
  {
    cat: '听感与评价',
    type: 'favorite',
    label: '红心收藏状态',
    hint: 'fav:true',
  },
  {
    cat: '标准音乐属性',
    type: 'lang',
    label: '歌词 / 音频语言',
    hint: 'lang:jp',
  },
  {
    cat: '标准音乐属性',
    type: 'grouping',
    label: '主分类 Grouping',
    hint: 'grouping:Vtuber',
  },
  {
    cat: '标准音乐属性',
    type: 'year',
    label: '发行年份区间',
    hint: 'year:2018..2025',
  },
  {
    cat: '标准音乐属性',
    type: 'format',
    label: '音频格式',
    hint: 'format:flac',
  },
  {
    cat: '标准音乐属性',
    type: 'artist',
    label: '艺人名',
    hint: 'artist:AZKi',
  },
  {
    cat: '标准音乐属性',
    type: 'album',
    label: '专辑名',
    hint: 'album:叶惠美',
  },
  {
    cat: '标准音乐属性',
    type: 'genre',
    label: '音乐流派',
    hint: 'genre:Electronic',
  },
  {
    cat: '标准音乐属性',
    type: 'composer',
    label: '作曲',
    hint: 'composer:baker',
  },
  {
    cat: '标准音乐属性',
    type: 'lyricist',
    label: '作词',
    hint: 'lyricist:…',
  },
  {
    cat: '标准音乐属性',
    type: 'arranger',
    label: '编曲',
    hint: 'arranger:…',
  },
  {
    cat: '标准音乐属性',
    type: 'comment',
    label: '备注 / 出处',
    hint: 'comment:主题曲',
  },
  {
    cat: '标准音乐属性',
    type: 'dir',
    label: '所在物理目录',
    hint: 'dir:AnimeSongs',
  },
]

const SORT_OPTIONS: readonly {
  id: string
  label: string
  sortBy: TrackSortBy
  sortOrder: SortOrder
}[] = [
  {
    id: 'default',
    label: '排序：默认相关',
    sortBy: 'default',
    sortOrder: 'asc',
  },
  {
    id: 'rating',
    label: '排序：评分从高到低',
    sortBy: 'rating',
    sortOrder: 'desc',
  },
  {
    id: 'bpm_desc',
    label: '排序：BPM 从快到慢',
    sortBy: 'bpm',
    sortOrder: 'desc',
  },
  {
    id: 'bpm_asc',
    label: '排序：BPM 从慢到快',
    sortBy: 'bpm',
    sortOrder: 'asc',
  },
  {
    id: 'added_desc',
    label: '排序：最近入库',
    sortBy: 'added_at',
    sortOrder: 'desc',
  },
]

function enrichedToPlayable(song: EnrichedSongItem) {
  return {
    id: song.id,
    title: song.title,
    artist: song.artist || '未知艺人',
    duration_seconds: song.duration_seconds ?? null,
    lyrics_source_kind: song.lyrics_source_kind,
    is_favorite: song.is_favorite,
    rating: song.rating,
  }
}

function formatTotalMinutes(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return '0m'
  const totalMin = Math.floor(seconds / 60)
  const hrs = Math.floor(totalMin / 60)
  const mins = totalMin % 60
  return hrs > 0 ? `${hrs}h ${mins}m` : `${mins}m`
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

  const tagSuggestions = useMemo(() => {
    const q = tagSearch.trim().toLowerCase()
    if (!q) return tagDict.slice(0, 8)
    return tagDict.filter((t) => t.normalized_name.includes(q)).slice(0, 10)
  }, [tagDict, tagSearch])

  const conditionCatalog = useMemo<ConditionCatalogEntry[]>(() => {
    const dynamic: ConditionCatalogEntry[] = customFieldKeys.map((cf) => ({
      cat: '自定义字段（自动发现）',
      type: 'field',
      fieldKey: cf.key,
      label: `${cf.key}（${cf.song_count} 首）`,
      hint: `field.${cf.key}`,
      suggestions: cf.top_values,
    }))
    return [...STATIC_CONDITION_CATALOG, ...dynamic]
  }, [customFieldKeys])

  const filteredConditionGroups = useMemo(() => {
    const q = condSearch.trim().toLowerCase()
    const grouped = new Map<string, ConditionCatalogEntry[]>()
    for (const item of conditionCatalog) {
      if (
        q &&
        !item.label.toLowerCase().includes(q) &&
        !item.hint.toLowerCase().includes(q) &&
        !item.cat.toLowerCase().includes(q)
      ) {
        continue
      }
      const list = grouped.get(item.cat) ?? []
      list.push(item)
      grouped.set(item.cat, list)
    }
    return Array.from(grouped.entries())
  }, [conditionCatalog, condSearch])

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

  const addCondition = (entry: ConditionCatalogEntry) => {
    const id = nextRuleId.current++
    let nextRule: BuilderRule
    switch (entry.type) {
      case 'bpm':
        nextRule = {
          id,
          type: 'bpm',
          preset: 'upbeat',
          min: 126,
          max: 155,
          customRange: false,
        }
        break
      case 'rating':
        nextRule = { id, type: 'rating', minStars: 4 }
        break
      case 'favorite':
        nextRule = { id, type: 'favorite', value: true }
        break
      case 'lang':
        nextRule = { id, type: 'lang', value: 'jp' }
        break
      case 'year':
        nextRule = { id, type: 'year', min: 2018, max: 2026 }
        break
      case 'format':
        nextRule = { id, type: 'format', value: 'flac' }
        break
      case 'field':
        nextRule = {
          id,
          type: 'field',
          fieldKey: entry.fieldKey ?? 'vtubername',
          value: entry.suggestions?.[0] ?? '',
        }
        break
      default:
        nextRule = { id, type: entry.type, value: '' }
        break
    }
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

  const selectedTagEntries = Object.entries(tagStates)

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
          {/* 1. 高扩展标签筛选（已选置顶 + 搜索联想 + 常用Top/层级树） */}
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
                  onClick={() => setTagBrowseTab('top')}
                  className="rounded px-2 py-0.5 transition"
                  style={{
                    background:
                      tagBrowseTab === 'top'
                        ? 'var(--bg-surface)'
                        : 'transparent',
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
                  onClick={() => setTagBrowseTab('tree')}
                  className="rounded px-2 py-0.5 transition"
                  style={{
                    background:
                      tagBrowseTab === 'tree'
                        ? 'var(--bg-surface)'
                        : 'transparent',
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
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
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
                        setTagMode(
                          name,
                          mode === 'include' ? 'exclude' : 'include',
                        )
                      }
                      title="点击切换包含/排除"
                      className="cursor-pointer"
                    >
                      {mode === 'include' ? '包含 +' : '排除 −'} {name}
                    </button>
                    <button
                      type="button"
                      aria-label={`移除标签 ${name}`}
                      onClick={() => removeTag(name)}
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
                onFocus={() => setTagSuggestOpen(true)}
                onChange={(e) => {
                  setTagSearch(e.target.value)
                  setTagSuggestOpen(true)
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
                          onClick={() =>
                            setTagMode(tagSearch.trim(), 'include')
                          }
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
                          onClick={() =>
                            setTagMode(tagSearch.trim(), 'exclude')
                          }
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
                            onClick={() => setTagMode(tag.name, 'include')}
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
                            onClick={() => setTagMode(tag.name, 'exclude')}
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
                        onClick={() => cycleTag(t.name)}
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
                        <span className="text-[10px] opacity-65">
                          {t.song_count}
                        </span>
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
                          onClick={() =>
                            setOpenGroups((prev) => ({
                              ...prev,
                              [group.groupName]: !expanded,
                            }))
                          }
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
                                  onClick={() => cycleTag(t.name)}
                                  className="inline-flex items-center gap-1 rounded-full border px-2 py-0.5 text-[11px]"
                                  style={
                                    mode === 'include'
                                      ? {
                                          background:
                                            'var(--signal-exclusive-soft)',
                                          borderColor:
                                            'var(--signal-exclusive)',
                                          color: 'var(--signal-exclusive)',
                                          fontWeight: 600,
                                        }
                                      : mode === 'exclude'
                                        ? {
                                            background:
                                              'rgba(201, 59, 59, 0.11)',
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

          {/* 2. 节奏与扩展属性条件 */}
          <div
            className="space-y-2.5 rounded-xl border p-3.5"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="text-xs font-semibold">
                2. 节奏体感与扩展属性条件
                <span
                  className="ml-1.5 font-normal text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  全部标准列与自定义字段均收于下方菜单
                </span>
              </div>
            </div>

            {rules.length === 0 ? (
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                尚未添加属性条件，点击「＋
                添加筛选条件」自由组合节奏、评分、语言或自定义字段。
              </div>
            ) : (
              <div className="space-y-2">
                {rules.map((rule) => {
                  const fieldMeta =
                    rule.type === 'field'
                      ? customFieldKeys.find((k) => k.key === rule.fieldKey)
                      : undefined
                  return (
                    <div
                      key={rule.id}
                      className="space-y-2 rounded-lg border p-2.5"
                      style={{
                        background: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="text-xs font-semibold">
                          {rule.type === 'bpm'
                            ? 'BPM 节奏体感'
                            : rule.type === 'rating'
                              ? '最低星级评分'
                              : rule.type === 'favorite'
                                ? '红心收藏状态'
                                : rule.type === 'lang'
                                  ? '歌词 / 音频语言'
                                  : rule.type === 'grouping'
                                    ? '主分类 Grouping'
                                    : rule.type === 'year'
                                      ? '发行年份区间'
                                      : rule.type === 'format'
                                        ? '音频格式'
                                        : rule.type === 'artist'
                                          ? '艺人名'
                                          : rule.type === 'album'
                                            ? '专辑名'
                                            : rule.type === 'genre'
                                              ? '音乐流派'
                                              : rule.type === 'composer'
                                                ? '作曲'
                                                : rule.type === 'lyricist'
                                                  ? '作词'
                                                  : rule.type === 'arranger'
                                                    ? '编曲'
                                                    : rule.type === 'comment'
                                                      ? '备注 / 出处'
                                                      : rule.type === 'dir'
                                                        ? '所在物理目录'
                                                        : `自定义字段：${rule.fieldKey}`}
                        </span>
                        <button
                          type="button"
                          aria-label="移除该筛选条件"
                          onClick={() => removeRule(rule.id)}
                          className="rounded p-0.5 hover:bg-[var(--bg-hover)]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          <X className="h-3.5 w-3.5" />
                        </button>
                      </div>

                      {rule.type === 'bpm' && (
                        <div className="space-y-2">
                          <div className="flex flex-wrap items-center gap-1.5">
                            {BPM_FEEL_PRESETS.map((p) => {
                              const active =
                                !rule.customRange && rule.preset === p.id
                              return (
                                <button
                                  key={p.id}
                                  type="button"
                                  onClick={() =>
                                    updateRule(rule.id, () => ({
                                      ...rule,
                                      preset: p.id,
                                      min: p.min,
                                      max: p.max,
                                      customRange: false,
                                    }))
                                  }
                                  className="rounded-md border px-2 py-1 text-[11px] transition"
                                  style={{
                                    background: active
                                      ? 'var(--accent-soft)'
                                      : 'var(--bg-surface)',
                                    borderColor: active
                                      ? 'var(--accent-primary)'
                                      : 'var(--border-subtle)',
                                    color: active
                                      ? 'var(--accent-primary)'
                                      : 'var(--text-secondary)',
                                    fontWeight: active ? 600 : 400,
                                  }}
                                >
                                  {p.label}{' '}
                                  <span className="opacity-65">
                                    {p.rangeLabel}
                                  </span>
                                </button>
                              )
                            })}
                            <button
                              type="button"
                              onClick={() =>
                                updateRule(rule.id, () => ({
                                  ...rule,
                                  customRange: !rule.customRange,
                                }))
                              }
                              className="text-[11px] hover:underline"
                              style={{ color: 'var(--accent-primary)' }}
                            >
                              {rule.customRange
                                ? '收起精确数值'
                                : '微调具体 BPM'}
                            </button>
                          </div>

                          {rule.customRange && (
                            <div className="flex items-center gap-2 text-xs">
                              <input
                                type="number"
                                aria-label="最小 BPM"
                                value={rule.min}
                                min={0}
                                max={300}
                                onChange={(e) =>
                                  updateRule(rule.id, () => ({
                                    ...rule,
                                    preset: null,
                                    min: Number(e.target.value) || 0,
                                  }))
                                }
                                className="h-7 w-20 rounded border px-2 text-xs"
                                style={{
                                  background: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                }}
                              />
                              <span>至</span>
                              <input
                                type="number"
                                aria-label="最大 BPM"
                                value={rule.max}
                                min={0}
                                max={300}
                                onChange={(e) =>
                                  updateRule(rule.id, () => ({
                                    ...rule,
                                    preset: null,
                                    max: Number(e.target.value) || 300,
                                  }))
                                }
                                className="h-7 w-20 rounded border px-2 text-xs"
                                style={{
                                  background: 'var(--bg-surface)',
                                  borderColor: 'var(--border-subtle)',
                                }}
                              />
                              <span style={{ color: 'var(--text-muted)' }}>
                                BPM
                              </span>
                            </div>
                          )}
                        </div>
                      )}

                      {rule.type === 'rating' && (
                        <select
                          aria-label="最低星级"
                          value={rule.minStars}
                          onChange={(e) =>
                            updateRule(rule.id, () => ({
                              ...rule,
                              minStars: Number(e.target.value),
                            }))
                          }
                          className="h-7 rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        >
                          <option value={3}>≥ 3.0 ★（还不错）</option>
                          <option value={3.5}>≥ 3.5 ★</option>
                          <option value={4}>≥ 4.0 ★（高分精选）</option>
                          <option value={4.5}>≥ 4.5 ★（心头爱）</option>
                          <option value={5}>5.0 ★（满分殿堂）</option>
                        </select>
                      )}

                      {rule.type === 'favorite' && (
                        <select
                          aria-label="红心收藏筛选"
                          value={rule.value ? 'true' : 'false'}
                          onChange={(e) =>
                            updateRule(rule.id, () => ({
                              ...rule,
                              value: e.target.value === 'true',
                            }))
                          }
                          className="h-7 rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        >
                          <option value="true">仅看已红心收藏</option>
                          <option value="false">排除红心收藏</option>
                        </select>
                      )}

                      {rule.type === 'lang' && (
                        <div className="flex flex-wrap items-center gap-1.5">
                          <input
                            type="text"
                            value={rule.value}
                            onChange={(e) =>
                              updateRule(rule.id, () => ({
                                ...rule,
                                value: e.target.value,
                              }))
                            }
                            placeholder="如 jp / zh / en / inst"
                            className="h-7 w-36 rounded border px-2 text-xs"
                            style={{
                              background: 'var(--bg-surface)',
                              borderColor: 'var(--border-subtle)',
                            }}
                          />
                          {['jp', 'zh', 'en', 'kr', 'inst'].map((code) => (
                            <button
                              key={code}
                              type="button"
                              onClick={() =>
                                updateRule(rule.id, () => ({
                                  ...rule,
                                  value: code,
                                }))
                              }
                              className="rounded border px-2 py-0.5 text-[11px]"
                              style={{
                                background:
                                  rule.value === code
                                    ? 'var(--accent-soft)'
                                    : 'var(--bg-surface)',
                                borderColor:
                                  rule.value === code
                                    ? 'var(--accent-primary)'
                                    : 'var(--border-subtle)',
                                color:
                                  rule.value === code
                                    ? 'var(--accent-primary)'
                                    : 'var(--text-secondary)',
                              }}
                            >
                              {code}
                            </button>
                          ))}
                        </div>
                      )}

                      {rule.type === 'year' && (
                        <div className="flex items-center gap-2 text-xs">
                          <input
                            type="number"
                            aria-label="起始年份"
                            value={rule.min}
                            onChange={(e) =>
                              updateRule(rule.id, () => ({
                                ...rule,
                                min: Number(e.target.value) || 1900,
                              }))
                            }
                            className="h-7 w-24 rounded border px-2 text-xs"
                            style={{
                              background: 'var(--bg-surface)',
                              borderColor: 'var(--border-subtle)',
                            }}
                          />
                          <span>至</span>
                          <input
                            type="number"
                            aria-label="结束年份"
                            value={rule.max}
                            onChange={(e) =>
                              updateRule(rule.id, () => ({
                                ...rule,
                                max: Number(e.target.value) || 2099,
                              }))
                            }
                            className="h-7 w-24 rounded border px-2 text-xs"
                            style={{
                              background: 'var(--bg-surface)',
                              borderColor: 'var(--border-subtle)',
                            }}
                          />
                        </div>
                      )}

                      {rule.type === 'format' && (
                        <select
                          aria-label="音频格式"
                          value={rule.value}
                          onChange={(e) =>
                            updateRule(rule.id, () => ({
                              ...rule,
                              value: e.target.value,
                            }))
                          }
                          className="h-7 rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        >
                          <option value="flac">FLAC 无损</option>
                          <option value="mp3">MP3</option>
                          <option value="m4a">M4A / AAC</option>
                          <option value="wav">WAV</option>
                          <option value="opus">Opus</option>
                        </select>
                      )}

                      {rule.type === 'field' && (
                        <div className="space-y-1.5">
                          <input
                            type="text"
                            value={rule.value}
                            onChange={(e) =>
                              updateRule(rule.id, () => ({
                                ...rule,
                                value: e.target.value,
                              }))
                            }
                            placeholder={`输入 ${rule.fieldKey} 的值…`}
                            className="h-7 w-full rounded border px-2 text-xs"
                            style={{
                              background: 'var(--bg-surface)',
                              borderColor: 'var(--border-subtle)',
                            }}
                          />
                          {fieldMeta && fieldMeta.top_values.length > 0 && (
                            <div className="flex flex-wrap gap-1">
                              {fieldMeta.top_values.slice(0, 8).map((val) => (
                                <button
                                  key={val}
                                  type="button"
                                  onClick={() =>
                                    updateRule(rule.id, () => ({
                                      ...rule,
                                      value: val,
                                    }))
                                  }
                                  className="rounded border px-2 py-0.5 text-[11px]"
                                  style={{
                                    background:
                                      rule.value === val
                                        ? 'var(--accent-soft)'
                                        : 'var(--bg-surface)',
                                    borderColor:
                                      rule.value === val
                                        ? 'var(--accent-primary)'
                                        : 'var(--border-subtle)',
                                    color:
                                      rule.value === val
                                        ? 'var(--accent-primary)'
                                        : 'var(--text-secondary)',
                                  }}
                                >
                                  {val}
                                </button>
                              ))}
                            </div>
                          )}
                        </div>
                      )}

                      {(rule.type === 'grouping' ||
                        rule.type === 'artist' ||
                        rule.type === 'album' ||
                        rule.type === 'genre' ||
                        rule.type === 'composer' ||
                        rule.type === 'lyricist' ||
                        rule.type === 'arranger' ||
                        rule.type === 'comment' ||
                        rule.type === 'dir') && (
                        <input
                          type="text"
                          value={rule.value}
                          onChange={(e) =>
                            updateRule(rule.id, () => ({
                              ...rule,
                              value: e.target.value,
                            }))
                          }
                          placeholder="输入筛选关键词…"
                          className="h-7 w-full rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        />
                      )}
                    </div>
                  )
                })}
              </div>
            )}

            {/* 分组可搜索式「＋ 添加筛选条件」弹出菜单 */}
            <div ref={condMenuRef} className="relative pt-0.5">
              <button
                type="button"
                onClick={() => setCondMenuOpen((v) => !v)}
                className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-dashed px-3 text-xs transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                style={{
                  borderColor: 'var(--border-strong)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Plus className="h-3.5 w-3.5" />
                <span>添加筛选条件（节奏 / 标准标签 / 自定义字段…）</span>
              </button>

              {condMenuOpen && (
                <div
                  className="absolute bottom-9 left-0 z-40 flex max-h-72 w-80 flex-col overflow-hidden rounded-xl border shadow-xl"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-strong)',
                  }}
                >
                  <div
                    className="border-b p-2"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <input
                      type="search"
                      value={condSearch}
                      onChange={(e) => setCondSearch(e.target.value)}
                      placeholder="搜索字段（如 bpm、语言、作曲、vtubername…）"
                      className="h-7 w-full rounded border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                      style={{
                        background: 'var(--bg-canvas)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                  </div>
                  <div className="overflow-y-auto p-1.5">
                    {filteredConditionGroups.length === 0 ? (
                      <div
                        className="py-4 text-center text-xs"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        没有匹配的字段
                      </div>
                    ) : (
                      filteredConditionGroups.map(([cat, entries]) => (
                        <div key={cat} className="mb-1.5 last:mb-0">
                          <div
                            className="px-2 py-1 text-[10px] font-semibold uppercase"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            {cat}
                          </div>
                          {entries.map((entry) => (
                            <button
                              key={`${entry.type}-${entry.fieldKey ?? ''}`}
                              type="button"
                              onClick={() => addCondition(entry)}
                              className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs hover:bg-[var(--bg-hover)]"
                            >
                              <span>{entry.label}</span>
                              <span
                                className="font-mono text-[10px]"
                                style={{ color: 'var(--text-muted)' }}
                              >
                                {entry.hint}
                              </span>
                            </button>
                          ))}
                        </div>
                      ))
                    )}
                  </div>
                </div>
              )}
            </div>
          </div>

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

        {/* 右栏：实时命中预览 */}
        <div className="flex min-h-0 flex-col gap-3 p-4 lg:overflow-hidden">
          <div className="grid shrink-0 grid-cols-3 gap-2">
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                实时命中曲目
              </div>
              <div
                className="mt-0.5 text-lg font-bold"
                style={{ color: 'var(--accent-primary)' }}
              >
                {preview?.total ?? 0}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                预计总时长
              </div>
              <div className="mt-0.5 text-lg font-bold">
                {formatTotalMinutes(preview?.total_duration_seconds ?? 0)}
              </div>
            </div>
            <div
              className="rounded-lg border p-2.5"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div
                className="text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                平均节奏体感
              </div>
              <div className="mt-0.5 text-sm font-bold">
                {describeBpmFeel(preview?.average_bpm)}
              </div>
            </div>
          </div>

          <div className="flex shrink-0 items-center justify-between gap-2 text-xs">
            <span style={{ color: 'var(--text-secondary)' }}>
              {previewFetching ? '正在实时检索…' : '命中曲目预览（点击试听）'}
            </span>
            <select
              aria-label="预览排序方式"
              value={sortOptionId}
              onChange={(e) => setSortOptionId(e.target.value)}
              className="h-7 rounded-md border px-2 text-[11px]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              {SORT_OPTIONS.map((opt) => (
                <option key={opt.id} value={opt.id}>
                  {opt.label}
                </option>
              ))}
            </select>
          </div>

          <div
            className="min-h-[260px] flex-1 divide-y overflow-y-auto rounded-xl border"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {!preview || preview.items.length === 0 ? (
              <div
                className="p-8 text-center text-xs"
                style={{ color: 'var(--text-muted)' }}
              >
                当前条件组合下暂无命中曲目，试试放宽节奏范围或减少标签限制。
              </div>
            ) : (
              preview.items.map((item, idx) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => {
                    const list = preview.items.map(enrichedToPlayable)
                    playFromList(
                      list,
                      idx,
                      playlistName.trim() || '实时拉歌预览',
                    )
                  }}
                  className="flex w-full items-center justify-between gap-2 px-3 py-2 text-left transition hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <div className="min-w-0 flex-1">
                    <div className="truncate text-xs font-medium">
                      {item.title}
                    </div>
                    <div
                      className="mt-0.5 flex flex-wrap items-center gap-1 text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <span className="truncate">
                        {item.artist || '未知艺人'}
                        {item.grouping ? ` · ${item.grouping}` : ''}
                      </span>
                      {item.tags.slice(0, 3).map((tg) => (
                        <span
                          key={tg}
                          className="rounded-full px-1.5 py-0 text-[10px]"
                          style={{
                            background: 'var(--bg-elevated)',
                            color: 'var(--text-secondary)',
                          }}
                        >
                          #{tg}
                        </span>
                      ))}
                    </div>
                  </div>
                  <div
                    className="flex shrink-0 items-center gap-2 font-mono text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {item.bpm != null && item.bpm > 0 && (
                      <span>{item.bpm} BPM</span>
                    )}
                    {item.rating > 0 && (
                      <span>{(item.rating / 2).toFixed(1)}★</span>
                    )}
                    <span>{formatDuration(item.duration_seconds)}</span>
                  </div>
                </button>
              ))
            )}
          </div>
        </div>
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
