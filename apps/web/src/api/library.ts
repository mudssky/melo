import {
  type UseInfiniteQueryResult,
  type UseMutationResult,
  type UseQueryResult,
  useInfiniteQuery,
  useMutation,
  useQuery,
} from '@tanstack/react-query'

import { apiGet, apiPost, resolveUrl, withApiTokenQuery } from './client'
import type { PlayerSnapshot, QueueItem } from './types'

/** 默认分页大小，与 daemon library API 对齐。 */
export const DEFAULT_LIBRARY_PAGE_SIZE = 50

/** 歌曲摘要（列表项）。 */
export type LibrarySongSummary = {
  /** 歌曲 ID。 */
  id: number
  /** 标题。 */
  title: string
  /** 艺术家名（可能为空）。 */
  artist?: string | null
  /** 时长（秒）。 */
  duration_seconds?: number | null
  /** 歌词来源类型。 */
  lyrics_source_kind: string
}

/** 歌曲详情。 */
export type LibrarySongDetail = {
  /** 歌曲 ID。 */
  id: number
  /** 标题。 */
  title: string
  /** 文件路径。 */
  path: string
  /** 时长（秒）。 */
  duration_seconds?: number | null
  /** 歌词原文。 */
  lyrics?: string | null
  /** 歌词来源类型。 */
  lyrics_source_kind: string
}

/** 分页歌曲列表。 */
export type LibrarySongPage = {
  /** 当前页条目。 */
  items: LibrarySongSummary[]
  /** 命中总数。 */
  total: number
  /** 实际 limit。 */
  limit: number
  /** 实际 offset。 */
  offset: number
}

/** 艺术家摘要。 */
export type LibraryArtistItem = {
  /** 艺术家 ID。 */
  id: number
  /** 名称。 */
  name: string
}

/** 专辑摘要。 */
export type LibraryAlbumItem = {
  /** 专辑 ID。 */
  id: number
  /** 标题。 */
  title: string
  /** 年份。 */
  year?: number | null
}

/** 库统计。 */
export type LibraryStatsResponse = {
  /** 歌曲数。 */
  songs: number
  /** 艺术家数。 */
  artists: number
  /** 专辑数。 */
  albums: number
}

/** 时间轴歌词行。 */
export type TimedLyricLine = {
  /** 时间戳（秒）。 */
  timestamp_seconds: number
  /** 歌词文本。 */
  text: string
}

/** 歌曲歌词响应。 */
export type LibraryLyricsResponse = {
  /** 歌曲 ID。 */
  song_id: number
  /** 纯文本歌词（兼容字段）。 */
  lyrics?: string | null
  /** 纯文本歌词。 */
  plain?: string | null
  /** 时间轴歌词。 */
  timed: TimedLyricLine[]
  /** 歌词来源类型。 */
  lyrics_source_kind: string
}

/** 队列追加请求体。 */
export type QueueAddRequest = {
  /** 待追加的队列项。 */
  items: QueueItem[]
}

/** TanStack Query key 工厂，便于失效与复用。 */
export const libraryKeys = {
  all: ['library'] as const,
  stats: () => [...libraryKeys.all, 'stats'] as const,
  songs: (limit: number) => [...libraryKeys.all, 'songs', { limit }] as const,
  song: (id: number) => [...libraryKeys.all, 'song', id] as const,
  lyrics: (id: number) => [...libraryKeys.all, 'lyrics', id] as const,
  artists: () => [...libraryKeys.all, 'artists'] as const,
  albums: () => [...libraryKeys.all, 'albums'] as const,
  search: (query: string, limit: number) =>
    [...libraryKeys.all, 'search', { query, limit }] as const,
}

/**
 * 拼接带查询串的路径。
 *
 * @param path 基础路径
 * @param params 查询参数；`undefined` 值会被跳过
 * @returns 带 query string 的路径
 */
function withQuery(
  path: string,
  params: Record<string, string | number | undefined>,
): string {
  const search = new URLSearchParams()
  for (const [key, value] of Object.entries(params)) {
    if (value === undefined) {
      continue
    }
    search.set(key, String(value))
  }
  const qs = search.toString()
  return qs ? `${path}?${qs}` : path
}

/**
 * 分页拉取歌曲列表。
 *
 * @param limit 页大小
 * @param offset 偏移
 * @returns 歌曲分页
 */
export async function fetchSongs(
  limit = DEFAULT_LIBRARY_PAGE_SIZE,
  offset = 0,
): Promise<LibrarySongPage> {
  return apiGet<LibrarySongPage>(
    withQuery('/api/library/songs', { limit, offset }),
  )
}

/**
 * 拉取单曲详情。
 *
 * @param songId 歌曲 ID
 * @returns 歌曲详情
 */
export async function fetchSongDetail(
  songId: number,
): Promise<LibrarySongDetail> {
  return apiGet<LibrarySongDetail>(`/api/library/songs/${songId}`)
}

/**
 * 构造歌曲音频 stream URL（供 HTMLAudioElement 使用）。
 *
 * @param songId 歌曲 ID
 * @returns 可请求的绝对或同源相对 URL
 */
export function songStreamUrl(songId: number): string {
  // HTMLAudio 无法自定义 Authorization；鉴权开启时走 query token
  return withApiTokenQuery(resolveUrl(`/api/library/songs/${songId}/stream`))
}

/**
 * 构造歌曲封面 URL（供 <img> 使用；鉴权走 query token）。
 *
 * @param songId 歌曲 ID
 * @returns 可请求的 artwork URL
 */
export function songArtworkUrl(songId: number): string {
  // <img> 无法自定义 Authorization；与 stream 同策略
  return withApiTokenQuery(resolveUrl(`/api/library/songs/${songId}/artwork`))
}

/**
 * 拉取歌曲歌词（plain / timed）。
 *
 * @param songId 歌曲 ID
 * @returns 歌词响应
 */
export async function fetchSongLyrics(
  songId: number,
): Promise<LibraryLyricsResponse> {
  return apiGet<LibraryLyricsResponse>(`/api/library/songs/${songId}/lyrics`)
}

/**
 * 拉取艺术家列表。
 *
 * @returns 艺术家数组
 */
export async function fetchArtists(): Promise<LibraryArtistItem[]> {
  return apiGet<LibraryArtistItem[]>('/api/library/artists')
}

/**
 * 拉取专辑列表。
 *
 * @returns 专辑数组
 */
export async function fetchAlbums(): Promise<LibraryAlbumItem[]> {
  return apiGet<LibraryAlbumItem[]>('/api/library/albums')
}

/**
 * SmartQuery 搜索歌曲。
 *
 * @param query 搜索文本
 * @param limit 页大小
 * @param offset 偏移
 * @returns 搜索分页结果
 */
export async function fetchSearch(
  query: string,
  limit = DEFAULT_LIBRARY_PAGE_SIZE,
  offset = 0,
): Promise<LibrarySongPage> {
  return apiGet<LibrarySongPage>(
    withQuery('/api/library/search', { query, limit, offset }),
  )
}

/**
 * 拉取库统计。
 *
 * @returns 统计结果
 */
export async function fetchStats(): Promise<LibraryStatsResponse> {
  return apiGet<LibraryStatsResponse>('/api/library/stats')
}

/**
 * 将歌曲加入播放队列（先取详情补齐 path）。
 *
 * @param songId 歌曲 ID
 * @param title 展示标题；缺省时用详情标题
 * @returns 最新播放器快照
 */
export async function addSongToQueue(
  songId: number,
  title?: string,
): Promise<PlayerSnapshot> {
  const detail = await fetchSongDetail(songId)
  const item: QueueItem = {
    song_id: songId,
    path: detail.path,
    title: title ?? detail.title,
    duration_seconds: detail.duration_seconds ?? null,
  }
  return apiPost<PlayerSnapshot>('/api/queue/add', {
    items: [item],
  } satisfies QueueAddRequest)
}

/**
 * 无限滚动歌曲列表 hook。
 *
 * @param limit 每页条数
 * @returns useInfiniteQuery 结果
 */
export function useSongs(
  limit = DEFAULT_LIBRARY_PAGE_SIZE,
): UseInfiniteQueryResult<
  { pages: LibrarySongPage[]; pageParams: number[] },
  Error
> {
  return useInfiniteQuery({
    queryKey: libraryKeys.songs(limit),
    queryFn: ({ pageParam }) => fetchSongs(limit, pageParam),
    initialPageParam: 0,
    getNextPageParam: (lastPage) => {
      const nextOffset = lastPage.offset + lastPage.items.length
      return nextOffset < lastPage.total ? nextOffset : undefined
    },
  })
}

/**
 * 库统计 hook。
 *
 * @returns useQuery 结果
 */
export function useStats(): UseQueryResult<LibraryStatsResponse, Error> {
  return useQuery({
    queryKey: libraryKeys.stats(),
    queryFn: fetchStats,
    staleTime: 30_000,
  })
}

/**
 * 艺术家列表 hook。
 *
 * @returns useQuery 结果
 */
export function useArtists(): UseQueryResult<LibraryArtistItem[], Error> {
  return useQuery({
    queryKey: libraryKeys.artists(),
    queryFn: fetchArtists,
  })
}

/**
 * 专辑列表 hook。
 *
 * @returns useQuery 结果
 */
export function useAlbums(): UseQueryResult<LibraryAlbumItem[], Error> {
  return useQuery({
    queryKey: libraryKeys.albums(),
    queryFn: fetchAlbums,
  })
}

/**
 * 单曲详情 hook（详情抽屉用）。
 *
 * @param songId 歌曲 ID；`null` 时不请求
 * @returns useQuery 结果
 */
export function useSongDetail(
  songId: number | null,
): UseQueryResult<LibrarySongDetail, Error> {
  return useQuery({
    queryKey: libraryKeys.song(songId ?? -1),
    queryFn: () => fetchSongDetail(songId as number),
    enabled: songId != null,
  })
}

/**
 * 搜索 hook；空 query 时不请求。
 *
 * @param query 搜索文本
 * @param limit 页大小
 * @returns useQuery 结果
 */
export function useSearch(
  query: string,
  limit = DEFAULT_LIBRARY_PAGE_SIZE,
): UseQueryResult<LibrarySongPage, Error> {
  const trimmed = query.trim()
  return useQuery({
    queryKey: libraryKeys.search(trimmed, limit),
    queryFn: () => fetchSearch(trimmed, limit, 0),
    enabled: trimmed.length > 0,
  })
}

/**
 * 加入队列 mutation。
 *
 * @returns useMutation 结果
 */
export function useAddToQueue(): UseMutationResult<
  PlayerSnapshot,
  Error,
  { songId: number; title?: string }
> {
  return useMutation({
    mutationFn: ({ songId, title }) => addSongToQueue(songId, title),
  })
}
