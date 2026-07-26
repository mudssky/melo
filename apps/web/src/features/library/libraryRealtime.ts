import { type QueryClient, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import { libraryKeys } from '@/api/library'
import { playlistKeys } from '@/api/playlist'
import {
  connectLibraryWs,
  connectPlaylistWs,
  type JsonWsSession,
} from '@/api/ws'

/** library / playlist 事件防抖窗口（毫秒）。 */
export const LIBRARY_REALTIME_DEBOUNCE_MS = 400

/** 解析后的媒体库 WS 事件。 */
export type LibraryWsEvent =
  | {
      type: 'scan_completed'
      queued_count: number
      source_label: string
    }
  | {
      type: 'song_updated'
      song_id: number
    }

/** 解析后的歌单 WS 事件。 */
export type PlaylistWsEvent = {
  type: 'playlist_mutated'
  name: string
  kind: string
  action: string
}

/**
 * 解析 library WS JSON；未知 type / 非法 JSON 返回 null（不炸）。
 *
 * @param raw 文本帧
 * @returns 事件或 null
 */
export function parseLibraryWsEvent(raw: string): LibraryWsEvent | null {
  try {
    const data = JSON.parse(raw) as unknown
    if (!data || typeof data !== 'object') {
      return null
    }
    const record = data as Record<string, unknown>
    const type = record.type
    if (type === 'scan_completed') {
      const queued =
        typeof record.queued_count === 'number' ? record.queued_count : 0
      const source =
        typeof record.source_label === 'string' ? record.source_label : ''
      return {
        type: 'scan_completed',
        queued_count: queued,
        source_label: source,
      }
    }
    if (type === 'song_updated') {
      const songId = record.song_id
      if (typeof songId !== 'number' || !Number.isFinite(songId)) {
        return null
      }
      return { type: 'song_updated', song_id: songId }
    }
    return null
  } catch {
    return null
  }
}

/**
 * 解析 playlist WS JSON；未知 type / 非法 JSON 返回 null。
 *
 * @param raw 文本帧
 * @returns 事件或 null
 */
export function parsePlaylistWsEvent(raw: string): PlaylistWsEvent | null {
  try {
    const data = JSON.parse(raw) as unknown
    if (!data || typeof data !== 'object') {
      return null
    }
    const record = data as Record<string, unknown>
    if (record.type !== 'playlist_mutated') {
      return null
    }
    if (typeof record.name !== 'string' || record.name.length === 0) {
      return null
    }
    return {
      type: 'playlist_mutated',
      name: record.name,
      kind: typeof record.kind === 'string' ? record.kind : 'static',
      action: typeof record.action === 'string' ? record.action : 'updated',
    }
  } catch {
    return null
  }
}

/** 待 flush 的 invalidate 目标集合。 */
export type RealtimeInvalidatePlan = {
  /** 是否失效全部 library keys。 */
  libraryAll: boolean
  /** 额外精确失效的 song id。 */
  songIds: Set<number>
  /** 是否失效全部 playlist keys。 */
  playlistAll: boolean
  /** 额外精确失效的歌单名。 */
  playlistNames: Set<string>
}

/**
 * 创建空 invalidate 计划。
 *
 * @returns 空计划
 */
export function createEmptyInvalidatePlan(): RealtimeInvalidatePlan {
  return {
    libraryAll: false,
    songIds: new Set(),
    playlistAll: false,
    playlistNames: new Set(),
  }
}

/**
 * 将 library 事件并入计划。
 *
 * @param plan 可变计划
 * @param event 事件
 * @returns 无
 */
export function absorbLibraryEvent(
  plan: RealtimeInvalidatePlan,
  event: LibraryWsEvent,
): void {
  plan.libraryAll = true
  if (event.type === 'song_updated') {
    plan.songIds.add(event.song_id)
  }
}

/**
 * 将 playlist 事件并入计划。
 *
 * @param plan 可变计划
 * @param event 事件
 * @returns 无
 */
export function absorbPlaylistEvent(
  plan: RealtimeInvalidatePlan,
  event: PlaylistWsEvent,
): void {
  plan.playlistAll = true
  plan.playlistNames.add(event.name)
}

/**
 * 执行计划中的 React Query invalidate。
 *
 * @param queryClient QueryClient
 * @param plan 计划
 * @returns 无
 */
export function flushRealtimeInvalidations(
  queryClient: QueryClient,
  plan: RealtimeInvalidatePlan,
): void {
  if (plan.libraryAll) {
    void queryClient.invalidateQueries({ queryKey: libraryKeys.all })
  }
  for (const songId of plan.songIds) {
    void queryClient.invalidateQueries({ queryKey: libraryKeys.song(songId) })
  }
  if (plan.playlistAll) {
    void queryClient.invalidateQueries({ queryKey: playlistKeys.all })
  }
  for (const name of plan.playlistNames) {
    void queryClient.invalidateQueries({
      queryKey: playlistKeys.detail(name),
    })
  }
}

/**
 * 创建防抖调度器：多次 schedule 合并为一次 flush。
 *
 * @param flush 实际执行函数
 * @param delayMs 防抖毫秒
 * @returns schedule / cancel / flushNow
 */
export function createDebouncedRunner(
  flush: () => void,
  delayMs: number = LIBRARY_REALTIME_DEBOUNCE_MS,
): {
  schedule: () => void
  cancel: () => void
  flushNow: () => void
} {
  let timer: ReturnType<typeof setTimeout> | null = null

  /**
   * 取消挂起的定时器。
   *
   * @returns 无
   */
  const cancel = (): void => {
    if (timer !== null) {
      clearTimeout(timer)
      timer = null
    }
  }

  /**
   * 立即执行并清空定时器。
   *
   * @returns 无
   */
  const flushNow = (): void => {
    cancel()
    flush()
  }

  /**
   * 防抖调度。
   *
   * @returns 无
   */
  const schedule = (): void => {
    cancel()
    timer = setTimeout(() => {
      timer = null
      flush()
    }, delayMs)
  }

  return { schedule, cancel, flushNow }
}

/**
 * 挂载 library + playlists 两路 WS，防抖失效 React Query。
 *
 * 行为：
 * - 事件合并 400ms 后一次 invalidate
 * - 重连 open 时标记全量 library/playlist 失效（补丢事件）
 * - 不订阅 player / task 进度
 *
 * @param options 可选注入（测试）
 * @returns 无
 */
export function useLibraryPlaylistRealtime(options?: {
  /** 注入 QueryClient；默认 useQueryClient() */
  queryClient?: QueryClient
  /** 注入 library 连接工厂 */
  connectLibrary?: typeof connectLibraryWs
  /** 注入 playlist 连接工厂 */
  connectPlaylist?: typeof connectPlaylistWs
  /** 防抖毫秒 */
  debounceMs?: number
}): void {
  const defaultClient = useQueryClient()
  const queryClient = options?.queryClient ?? defaultClient
  const connectLibrary = options?.connectLibrary ?? connectLibraryWs
  const connectPlaylist = options?.connectPlaylist ?? connectPlaylistWs
  const debounceMs = options?.debounceMs ?? LIBRARY_REALTIME_DEBOUNCE_MS

  useEffect(() => {
    const plan = createEmptyInvalidatePlan()

    const runner = createDebouncedRunner(() => {
      flushRealtimeInvalidations(queryClient, plan)
      plan.libraryAll = false
      plan.playlistAll = false
      plan.songIds.clear()
      plan.playlistNames.clear()
    }, debounceMs)

    const librarySession: JsonWsSession = connectLibrary({
      onOpen: () => {
        // 重连后补一次全量，避免断线期间丢事件
        plan.libraryAll = true
        runner.schedule()
      },
      onMessage: (raw) => {
        const event = parseLibraryWsEvent(raw)
        if (!event) {
          return
        }
        absorbLibraryEvent(plan, event)
        runner.schedule()
      },
    })

    const playlistSession: JsonWsSession = connectPlaylist({
      onOpen: () => {
        plan.playlistAll = true
        runner.schedule()
      },
      onMessage: (raw) => {
        const event = parsePlaylistWsEvent(raw)
        if (!event) {
          return
        }
        absorbPlaylistEvent(plan, event)
        runner.schedule()
      },
    })

    return () => {
      runner.cancel()
      librarySession.close()
      playlistSession.close()
    }
  }, [connectLibrary, connectPlaylist, debounceMs, queryClient])
}
