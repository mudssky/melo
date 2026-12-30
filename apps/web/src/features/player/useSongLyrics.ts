import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import { parseRichLyrics, type RichLyricLine } from '../../lib/lyrics'

/** 歌词数据较稳定，前端内存缓存 5 分钟免重复请求；编辑或写回歌词时由 `invalidateQueries` 即时失效。 */
export const SONG_LYRICS_STALE_TIME_MS = 5 * 60_000

/** 切走后保留歌词缓存 30 分钟，来回切歌与单曲循环零重复请求。 */
export const SONG_LYRICS_GC_TIME_MS = 30 * 60_000

/**
 * 构造单曲歌词查询的统一 TanStack Query Key。
 *
 * # 参数
 * - `songId`：歌曲 ID（空值表示未选中）
 *
 * # 返回值
 * - `readonly ['song-lyrics', number | null | undefined]`：统一查询键
 */
export function songLyricsQueryKey(songId: number | null | undefined) {
  return ['song-lyrics', songId] as const
}

/**
 * 统一获取并长缓存单曲歌词（供沉浸播放页、悬浮歌词条、迷你播放器与桌面歌词窗共享）。
 *
 * 所有消费端复用同一 `['song-lyrics', songId]` 缓存条目，避免多处组件同时开启时重复请求或
 * 因默认 15s `staleTime` 导致切歌频繁触发 `304` 协商。
 *
 * # 参数
 * - `songId`：目标歌曲 ID
 * - `enabled`：是否允许发起查询（默认 `true`，仅在 `songId != null` 时真正生效）
 *
 * # 返回值
 * - TanStack Query 查询结果（`data` 为单曲歌词响应）
 */
export function useSongLyrics(
  songId: number | null | undefined,
  enabled = true,
) {
  return useQuery({
    queryKey: songLyricsQueryKey(songId),
    enabled: enabled && songId != null,
    staleTime: SONG_LYRICS_STALE_TIME_MS,
    gcTime: SONG_LYRICS_GC_TIME_MS,
    queryFn: async () => {
      if (songId == null) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}/lyrics', {
        params: { path: { id: songId } },
      })
      return unwrapApiData(resp)
    },
  })
}

/**
 * 基于 `useSongLyrics` 派生已归一化的富歌词时间轴行（供沉浸播放页与悬浮歌词条共享，避免重复映射 `timed`）。
 *
 * # 参数
 * - `songId`：目标歌曲 ID
 * - `enabled`：是否允许发起查询
 * - `durationSeconds`：当前曲目总时长（秒），用于最后一行末字扫色估算
 *
 * # 返回值
 * - `{ data, timedLines }`：原始歌词响应与解析后的富歌词行数组
 */
export function useRichSongLyrics(
  songId: number | null | undefined,
  enabled: boolean,
  durationSeconds?: number | null,
): {
  data: ReturnType<typeof useSongLyrics>['data']
  timedLines: RichLyricLine[]
} {
  const { data } = useSongLyrics(songId, enabled)
  const timedLines = useMemo(() => {
    if (!data) return []
    const fallbackTimed =
      data.timed && data.timed.length > 0
        ? data.timed.map((line) => ({
            timestampSeconds: line.timestamp_seconds,
            text: line.text,
          }))
        : null
    return parseRichLyrics(
      data.raw ?? data.lyrics ?? data.plain,
      fallbackTimed,
      durationSeconds ?? undefined,
    )
  }, [data, durationSeconds])

  return { data, timedLines }
}
