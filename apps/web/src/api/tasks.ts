import {
  type UseQueryResult,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState } from 'react'

import { ApiClientError, apiGet } from './client'
import { connectJsonWs, type JsonWsSession } from './ws'

/** 运行时任务种类。 */
export type RuntimeTaskKind = 'library_scan' | string

/** 运行时任务阶段（与 daemon snake_case 对齐）。 */
export type RuntimeTaskPhase =
  | 'discovering'
  | 'prewarming'
  | 'indexing'
  | 'completed'
  | 'failed'
  | string

/** 运行时任务快照。 */
export type RuntimeTaskSnapshot = {
  /** 任务 ID。 */
  task_id: string
  /** 任务种类。 */
  kind: RuntimeTaskKind
  /** 当前阶段。 */
  phase: RuntimeTaskPhase
  /** 来源标签。 */
  source_label: string
  /** 已发现数。 */
  discovered_count: number
  /** 已索引数。 */
  indexed_count: number
  /** 已入队数。 */
  queued_count: number
  /** 当前处理项。 */
  current_item_name?: string | null
  /** 最近错误。 */
  last_error?: string | null
}

/** GET /api/tasks/current 响应 data。 */
export type TasksCurrentResponse = {
  /** 当前任务；无则为 null。 */
  task: RuntimeTaskSnapshot | null
}

/** Query keys。 */
export const taskKeys = {
  all: ['tasks'] as const,
  current: () => [...taskKeys.all, 'current'] as const,
}

/** 无活动任务时的轮询间隔（毫秒）。 */
export const TASK_POLL_IDLE_MS = 4000

/** 有活动任务时的轮询间隔（毫秒）。 */
export const TASK_POLL_ACTIVE_MS = 1200

/** 完成后自动 dismiss 延迟（毫秒）。 */
export const TASK_COMPLETED_AUTO_DISMISS_MS = 4000

/** 查询错误 toast 自动消失毫秒。 */
export const TASK_QUERY_ERROR_AUTO_DISMISS_MS = 5000

/** TUI WebSocket 路径（可选推送 active_task）。 */
export const TUI_WS_PATH = '/api/ws/tui'

/**
 * 拉取当前 runtime task。
 *
 * @returns 当前任务响应
 */
export async function fetchTasksCurrent(): Promise<TasksCurrentResponse> {
  return apiGet<TasksCurrentResponse>('/api/tasks/current')
}

/**
 * 判断 phase 是否为进行中。
 *
 * @param phase 阶段
 * @returns 是否 in-progress
 */
export function isRuntimeTaskActive(
  phase: RuntimeTaskPhase | null | undefined,
): boolean {
  if (!phase) {
    return false
  }
  return (
    phase === 'discovering' || phase === 'prewarming' || phase === 'indexing'
  )
}

/**
 * 判断 phase 是否为终态。
 *
 * @param phase 阶段
 * @returns 是否 terminal
 */
export function isRuntimeTaskTerminal(
  phase: RuntimeTaskPhase | null | undefined,
): boolean {
  return phase === 'completed' || phase === 'failed'
}

/**
 * phase 中文标签。
 *
 * @param phase 阶段
 * @returns 展示文案
 */
export function runtimeTaskPhaseLabel(phase: RuntimeTaskPhase): string {
  switch (phase) {
    case 'discovering':
      return '发现文件'
    case 'prewarming':
      return '预热索引'
    case 'indexing':
      return '持续索引'
    case 'completed':
      return '已完成'
    case 'failed':
      return '失败'
    default:
      return String(phase)
  }
}

/**
 * 计算 0–100 进度百分比（无 discovered 时用 indeterminate 语义返回 null）。
 *
 * @param task 快照
 * @returns 百分比或 null
 */
export function runtimeTaskProgressPercent(
  task: RuntimeTaskSnapshot | null | undefined,
): number | null {
  if (!task) {
    return null
  }
  const total = task.discovered_count
  if (total <= 0) {
    return task.phase === 'completed' ? 100 : null
  }
  const ratio = Math.min(1, Math.max(0, task.indexed_count / total))
  return Math.round(ratio * 100)
}

/**
 * 从 TUI WS 帧中提取 active_task。
 *
 * @param raw JSON 文本
 * @returns 任务或 null（无/非法）
 */
export function parseTuiActiveTask(
  raw: string,
): RuntimeTaskSnapshot | null | undefined {
  try {
    const data = JSON.parse(raw) as unknown
    if (!data || typeof data !== 'object') {
      return undefined
    }
    const record = data as Record<string, unknown>
    // TuiSnapshot 可能是整包，也可能包在 data 下
    const root =
      record.active_task !== undefined
        ? record
        : record.data && typeof record.data === 'object'
          ? (record.data as Record<string, unknown>)
          : null
    if (!root || !('active_task' in root)) {
      return undefined
    }
    const active = root.active_task
    if (active == null) {
      return null
    }
    if (typeof active !== 'object') {
      return undefined
    }
    const task = active as Record<string, unknown>
    if (typeof task.task_id !== 'string' || typeof task.phase !== 'string') {
      return undefined
    }
    return {
      task_id: task.task_id,
      kind: typeof task.kind === 'string' ? task.kind : 'library_scan',
      phase: task.phase,
      source_label:
        typeof task.source_label === 'string' ? task.source_label : '',
      discovered_count:
        typeof task.discovered_count === 'number' ? task.discovered_count : 0,
      indexed_count:
        typeof task.indexed_count === 'number' ? task.indexed_count : 0,
      queued_count:
        typeof task.queued_count === 'number' ? task.queued_count : 0,
      current_item_name:
        typeof task.current_item_name === 'string'
          ? task.current_item_name
          : null,
      last_error: typeof task.last_error === 'string' ? task.last_error : null,
    }
  } catch {
    return undefined
  }
}

/**
 * 当前 runtime task 查询 hook（短轮询；有任务时更快）。
 *
 * @returns useQuery 结果
 */
export function useTasksCurrent(): UseQueryResult<TasksCurrentResponse, Error> {
  return useQuery({
    queryKey: taskKeys.current(),
    queryFn: async (): Promise<TasksCurrentResponse> => {
      try {
        return await fetchTasksCurrent()
      } catch (error) {
        // 旧 daemon / 未部署路由：视为无任务，避免顶部 404 刷屏
        if (error instanceof ApiClientError && error.code === 404) {
          return { task: null }
        }
        throw error
      }
    },
    refetchInterval: (query) => {
      const phase = query.state.data?.task?.phase
      return isRuntimeTaskActive(phase)
        ? TASK_POLL_ACTIVE_MS
        : TASK_POLL_IDLE_MS
    },
    retry: (count, error) => {
      if (error instanceof ApiClientError && error.code === 404) {
        return false
      }
      return count < 2
    },
  })
}

export type UseRuntimeTaskBannerResult = {
  /** 当前应展示的任务（已应用 dismiss）。 */
  task: RuntimeTaskSnapshot | null
  /** 是否可见。 */
  visible: boolean
  /** 用户关闭。 */
  dismiss: () => void
  /** 查询错误文案。 */
  queryError: string | null
}

/**
 * 运行时任务 banner 状态：轮询 + 可选 TUI WS 推送；完成自动 dismiss。
 *
 * **不** invalidate library 列表（与 ws-refresh 分通道）。
 *
 * @returns banner 状态
 */
export function useRuntimeTaskBanner(): UseRuntimeTaskBannerResult {
  const queryClient = useQueryClient()
  const query = useTasksCurrent()
  const [dismissedId, setDismissedId] = useState<string | null>(null)
  const autoTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  // TUI WS 推送：仅更新 task query 缓存，不触碰 libraryKeys
  useEffect(() => {
    let session: JsonWsSession | null = null
    try {
      session = connectJsonWs(TUI_WS_PATH, {
        onMessage: (raw) => {
          const parsed = parseTuiActiveTask(raw)
          if (parsed === undefined) {
            return
          }
          queryClient.setQueryData<TasksCurrentResponse>(taskKeys.current(), {
            task: parsed,
          })
        },
      })
    } catch {
      // WS 失败时仅靠 HTTP 轮询
    }
    return () => {
      session?.close()
    }
  }, [queryClient])

  const task = query.data?.task ?? null

  // 新任务到来时清除旧 dismiss
  useEffect(() => {
    if (task && dismissedId && task.task_id !== dismissedId) {
      setDismissedId(null)
    }
  }, [task, dismissedId])

  // Completed 自动 dismiss
  useEffect(() => {
    if (autoTimerRef.current) {
      clearTimeout(autoTimerRef.current)
      autoTimerRef.current = null
    }
    if (!task || task.phase !== 'completed') {
      return
    }
    if (dismissedId === task.task_id) {
      return
    }
    autoTimerRef.current = setTimeout(() => {
      setDismissedId(task.task_id)
    }, TASK_COMPLETED_AUTO_DISMISS_MS)
    return () => {
      if (autoTimerRef.current) {
        clearTimeout(autoTimerRef.current)
        autoTimerRef.current = null
      }
    }
  }, [task, dismissedId])

  const [queryErrorDismissed, setQueryErrorDismissed] = useState(false)
  const queryErrorRaw =
    query.isError && query.error instanceof Error
      ? query.error.message
      : query.isError
        ? '任务状态不可用'
        : null

  // 新错误出现时允许再次展示
  useEffect(() => {
    if (query.isError) {
      setQueryErrorDismissed(false)
    }
  }, [query.isError])

  // 查询错误自动消失
  useEffect(() => {
    if (!queryErrorRaw || queryErrorDismissed) {
      return
    }
    const timer = setTimeout(() => {
      setQueryErrorDismissed(true)
    }, TASK_QUERY_ERROR_AUTO_DISMISS_MS)
    return () => {
      clearTimeout(timer)
    }
  }, [queryErrorRaw, queryErrorDismissed])

  const dismiss = useCallback(() => {
    if (task?.task_id) {
      setDismissedId(task.task_id)
    }
    setQueryErrorDismissed(true)
  }, [task?.task_id])

  const visible =
    task != null &&
    dismissedId !== task.task_id &&
    (isRuntimeTaskActive(task.phase) || isRuntimeTaskTerminal(task.phase))

  return {
    task: visible ? task : null,
    visible,
    dismiss,
    queryError: queryErrorRaw && !queryErrorDismissed ? queryErrorRaw : null,
  }
}
