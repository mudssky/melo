import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useMemo } from 'react'
import {
  createApiClient,
  type SortOrder,
  type TrackSortBy,
  unwrapApiData,
  type ViewPreferenceRecord,
} from '../../api/client'

export interface TrackSortOption {
  value: TrackSortBy
  label: string
  defaultOrder: SortOrder
}

/** 曲目列表统一排序维度配置（前后端共享契约）。 */
export const TRACK_SORT_OPTIONS: TrackSortOption[] = [
  { value: 'default', label: '默认顺序', defaultOrder: 'asc' },
  { value: 'added_at', label: '加入时间', defaultOrder: 'desc' },
  { value: 'file_mtime', label: '文件修改时间', defaultOrder: 'desc' },
  { value: 'title', label: '标题', defaultOrder: 'asc' },
  { value: 'artist', label: '艺人', defaultOrder: 'asc' },
  { value: 'rating', label: '评分', defaultOrder: 'desc' },
  { value: 'duration', label: '时长', defaultOrder: 'asc' },
  { value: 'path', label: '路径 / 文件名', defaultOrder: 'asc' },
]

/** 各类列表行共用的最小排序字段集合。 */
export interface SortableTrackLike {
  id: number
  title: string
  artist?: string | null
  duration_seconds?: number | null
  is_favorite?: boolean
  rating?: number
  added_at?: string | null
  file_mtime?: number | null
  relative_path?: string | null
}

/**
 * 获取某排序字段首次切换时的自然默认方向（时间/评分默认降序，其余默认升序）。
 *
 * # 参数
 * - `sortBy`：排序维度
 *
 * # 返回值
 * - `SortOrder`：默认方向
 */
export function defaultOrderForSort(sortBy: TrackSortBy): SortOrder {
  const found = TRACK_SORT_OPTIONS.find((item) => item.value === sortBy)
  return found?.defaultOrder ?? 'asc'
}

/**
 * 将曲目的 `added_at`（RFC3339）或 `file_mtime`（Unix 秒）格式化为等宽紧凑日期字符串。
 *
 * # 参数
 * - `addedAt`：入库时间（RFC3339）
 * - `fileMtime`：文件修改时间（Unix 秒）
 * - `sortBy`：当前排序维度（为 `file_mtime` 时优先展示文件时间）
 *
 * # 返回值
 * - `{ short: string; full: string }`：表格展示短文本与 hover 完整时间提示
 */
export function formatTrackDate(
  addedAt?: string | null,
  fileMtime?: number | null,
  sortBy?: TrackSortBy,
): { short: string; full: string } {
  let date: Date | null = null
  if (sortBy === 'file_mtime' && fileMtime && fileMtime > 0) {
    date = new Date(fileMtime * 1000)
  } else if (addedAt && addedAt.trim().length > 0) {
    const parsed = new Date(addedAt)
    if (!Number.isNaN(parsed.getTime())) {
      date = parsed
    }
  } else if (fileMtime && fileMtime > 0) {
    date = new Date(fileMtime * 1000)
  }

  if (!date || Number.isNaN(date.getTime())) {
    return { short: '—', full: '未知时间' }
  }
  const yyyy = date.getFullYear()
  const mm = String(date.getMonth() + 1).padStart(2, '0')
  const dd = String(date.getDate()).padStart(2, '0')
  const hh = String(date.getHours()).padStart(2, '0')
  const mi = String(date.getMinutes()).padStart(2, '0')
  return {
    short: `${yyyy}-${mm}-${dd}`,
    full: `${yyyy}-${mm}-${dd} ${hh}:${mi}`,
  }
}

/**
 * 稳定多维度客户端曲目排序（用于文件夹视图与全量加载的歌单详情，规则与后端 SQL `build_song_order_sql` 对齐）。
 *
 * # 参数
 * - `items`：原始曲目数组（不会被原地修改）
 * - `sortBy`：排序维度
 * - `sortOrder`：升序或降序
 *
 * # 返回值
 * - `T[]`：排序后的新数组
 */
export function sortTrackItems<T extends SortableTrackLike>(
  items: readonly T[],
  sortBy: TrackSortBy,
  sortOrder: SortOrder,
): T[] {
  if (sortBy === 'default') {
    return sortOrder === 'desc' ? [...items].reverse() : [...items]
  }
  const dir = sortOrder === 'asc' ? 1 : -1
  return [...items].sort((a, b) => {
    let cmp = 0
    switch (sortBy) {
      case 'added_at': {
        const ta = a.added_at ?? ''
        const tb = b.added_at ?? ''
        cmp = ta.localeCompare(tb) * dir
        break
      }
      case 'file_mtime': {
        cmp = ((a.file_mtime ?? 0) - (b.file_mtime ?? 0)) * dir
        break
      }
      case 'title': {
        cmp =
          a.title
            .toLowerCase()
            .localeCompare(b.title.toLowerCase(), 'zh-Hans-CN') * dir
        break
      }
      case 'artist': {
        const aa = (a.artist ?? '').trim()
        const bb = (b.artist ?? '').trim()
        // 空艺人始终排在末尾，不受升降序翻转干扰
        if (!aa && bb) return 1
        if (aa && !bb) return -1
        cmp =
          aa.toLowerCase().localeCompare(bb.toLowerCase(), 'zh-Hans-CN') * dir
        if (cmp === 0) {
          cmp = a.title
            .toLowerCase()
            .localeCompare(b.title.toLowerCase(), 'zh-Hans-CN')
        }
        break
      }
      case 'rating': {
        cmp = ((a.rating ?? 0) - (b.rating ?? 0)) * dir
        if (cmp === 0) {
          cmp =
            (Number(Boolean(a.is_favorite)) - Number(Boolean(b.is_favorite))) *
            dir
        }
        if (cmp === 0) {
          cmp = a.title
            .toLowerCase()
            .localeCompare(b.title.toLowerCase(), 'zh-Hans-CN')
        }
        break
      }
      case 'duration': {
        const da = a.duration_seconds
        const db = b.duration_seconds
        if (da == null && db != null) return 1
        if (da != null && db == null) return -1
        cmp = ((da ?? 0) - (db ?? 0)) * dir
        break
      }
      case 'path': {
        const pa = (a.relative_path ?? a.title).toLowerCase()
        const pb = (b.relative_path ?? b.title).toLowerCase()
        cmp = pa.localeCompare(pb, 'zh-Hans-CN') * dir
        break
      }
    }
    if (cmp !== 0) return cmp
    return (a.id - b.id) * dir
  })
}

/**
 * 读取并持久化指定视图的排序偏好（保存至后端 SQLite `view_preferences`，跨设备与重启同步）。
 *
 * # 参数
 * - `viewKey`：视图唯一键（如 `library`、`favorites`、`folders`、`playlist:VocaloidCN`）
 * - `defaultSortBy`：后端尚未保存该视图偏好时的默认排序维度
 * - `defaultSortOrder`：后端尚未保存该视图偏好时的默认排序方向
 *
 * # 返回值
 * - 当前生效排序状态及更新函数（`setSort`、`toggleColumnSort`、`toggleOrder`）
 */
export function useViewSortPreference(
  viewKey: string,
  defaultSortBy: TrackSortBy,
  defaultSortOrder: SortOrder,
) {
  const queryClient = useQueryClient()

  const { data: allPrefs = [] } = useQuery({
    queryKey: ['view-preferences'],
    staleTime: 60_000,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/user/view-preferences')
      return unwrapApiData(resp).items
    },
  })

  const active = useMemo(() => {
    const matched = allPrefs.find((item) => item.view_key === viewKey)
    return {
      sortBy: matched?.sort_by ?? defaultSortBy,
      sortOrder: matched?.sort_order ?? defaultSortOrder,
    }
  }, [allPrefs, viewKey, defaultSortBy, defaultSortOrder])

  const mutation = useMutation({
    mutationFn: async (next: { sortBy: TrackSortBy; sortOrder: SortOrder }) => {
      const api = createApiClient()
      const resp = await api.PUT('/api/user/view-preferences/{view_key}', {
        params: { path: { view_key: viewKey } },
        body: {
          sort_by: next.sortBy,
          sort_order: next.sortOrder,
        },
      })
      return unwrapApiData(resp)
    },
    onMutate: async (next) => {
      queryClient.setQueryData<ViewPreferenceRecord[]>(
        ['view-preferences'],
        (old = []) => {
          const updated: ViewPreferenceRecord = {
            view_key: viewKey,
            sort_by: next.sortBy,
            sort_order: next.sortOrder,
            updated_at: new Date().toISOString(),
          }
          const idx = old.findIndex((item) => item.view_key === viewKey)
          if (idx >= 0) {
            const copy = [...old]
            copy[idx] = updated
            return copy
          }
          return [...old, updated]
        },
      )
    },
    onSettled: () => {
      void queryClient.invalidateQueries({ queryKey: ['view-preferences'] })
    },
  })

  const setSort = useCallback(
    (nextSortBy: TrackSortBy, nextSortOrder?: SortOrder) => {
      const resolvedOrder = nextSortOrder ?? defaultOrderForSort(nextSortBy)
      mutation.mutate({ sortBy: nextSortBy, sortOrder: resolvedOrder })
    },
    [mutation],
  )

  const toggleOrder = useCallback(() => {
    mutation.mutate({
      sortBy: active.sortBy,
      sortOrder: active.sortOrder === 'asc' ? 'desc' : 'asc',
    })
  }, [active.sortBy, active.sortOrder, mutation])

  const toggleColumnSort = useCallback(
    (column: TrackSortBy) => {
      if (active.sortBy === column) {
        mutation.mutate({
          sortBy: column,
          sortOrder: active.sortOrder === 'asc' ? 'desc' : 'asc',
        })
      } else {
        mutation.mutate({
          sortBy: column,
          sortOrder: defaultOrderForSort(column),
        })
      }
    },
    [active.sortBy, active.sortOrder, mutation],
  )

  return {
    sortBy: active.sortBy,
    sortOrder: active.sortOrder,
    isSaving: mutation.isPending,
    setSort,
    toggleOrder,
    toggleColumnSort,
  }
}
