import {
  type UseMutationResult,
  type UseQueryResult,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'

import { apiDelete, apiGet, apiPost } from './client'

/** 歌单类型（与 daemon kind 字段对齐）。 */
export type PlaylistKind = 'static' | 'smart' | 'ephemeral' | string

/** 歌单列表摘要。 */
export type PlaylistSummary = {
  /** 歌单名。 */
  name: string
  /** 类型：static / smart / ephemeral。 */
  kind: PlaylistKind
  /** 歌曲数。 */
  count: number
  /** 可选描述。 */
  description?: string | null
}

/** 预览歌曲。 */
export type PlaylistSong = {
  /** 歌曲 ID。 */
  id: number
  /** 标题。 */
  title: string
}

/** 歌单详情。 */
export type PlaylistDetail = {
  /** 歌单名。 */
  name: string
  /** 类型。 */
  kind: PlaylistKind
  /** 歌曲数。 */
  count: number
  /** 可选描述。 */
  description?: string | null
  /** 曲目列表。 */
  songs: PlaylistSong[]
}

/** 创建请求。 */
export type PlaylistCreateRequest = {
  /** 歌单名。 */
  name: string
  /** 可选描述。 */
  description?: string | null
}

/** 变更结果。 */
export type PlaylistMutationResponse = {
  /** 歌单名。 */
  name: string
  /** 影响行数。 */
  affected?: number
}

/** 载入模式。 */
export type PlaylistLoadMode = 'replace' | 'append'

/** 载入响应。 */
export type PlaylistLoadResponse = {
  /** 歌单名。 */
  name: string
  /** 模式。 */
  mode: string
  /** 载入曲目数。 */
  count: number
  /** 是否触发播放。 */
  played: boolean
}

/** Query key 工厂。 */
export const playlistKeys = {
  all: ['playlists'] as const,
  list: () => [...playlistKeys.all, 'list'] as const,
  detail: (name: string) => [...playlistKeys.all, 'detail', name] as const,
}

/**
 * 编码路径中的歌单名。
 *
 * @param name 歌单名
 * @returns URL 安全片段
 */
export function encodePlaylistName(name: string): string {
  return encodeURIComponent(name)
}

/**
 * 拉取歌单列表。
 *
 * @returns 歌单摘要数组
 */
export async function fetchPlaylists(): Promise<PlaylistSummary[]> {
  return apiGet<PlaylistSummary[]>('/api/playlists')
}

/**
 * 拉取歌单详情。
 *
 * @param name 歌单名
 * @returns 详情
 */
export async function fetchPlaylistDetail(
  name: string,
): Promise<PlaylistDetail> {
  return apiGet<PlaylistDetail>(`/api/playlists/${encodePlaylistName(name)}`)
}

/**
 * 创建静态歌单。
 *
 * @param body 创建请求
 * @returns 变更结果
 */
export async function createPlaylist(
  body: PlaylistCreateRequest,
): Promise<PlaylistMutationResponse> {
  return apiPost<PlaylistMutationResponse>('/api/playlists', body)
}

/**
 * 删除静态歌单。
 *
 * @param name 歌单名
 * @returns 变更结果
 */
export async function deletePlaylist(
  name: string,
): Promise<PlaylistMutationResponse> {
  return apiDelete<PlaylistMutationResponse>(
    `/api/playlists/${encodePlaylistName(name)}`,
  )
}

/**
 * 重命名静态歌单。
 *
 * @param name 原名
 * @param nextName 新名
 * @returns 变更结果
 */
export async function renamePlaylist(
  name: string,
  nextName: string,
): Promise<PlaylistMutationResponse> {
  return apiPost<PlaylistMutationResponse>(
    `/api/playlists/${encodePlaylistName(name)}/rename`,
    { name: nextName },
  )
}

/**
 * 向静态歌单添加歌曲。
 *
 * @param name 歌单名
 * @param songIds 歌曲 ID 列表
 * @returns 变更结果
 */
export async function addSongsToPlaylist(
  name: string,
  songIds: number[],
): Promise<PlaylistMutationResponse> {
  return apiPost<PlaylistMutationResponse>(
    `/api/playlists/${encodePlaylistName(name)}/add`,
    { song_ids: songIds },
  )
}

/**
 * 从静态歌单移除歌曲。
 *
 * @param name 歌单名
 * @param songIds 歌曲 ID 列表
 * @returns 变更结果
 */
export async function removeSongsFromPlaylist(
  name: string,
  songIds: number[],
): Promise<PlaylistMutationResponse> {
  return apiPost<PlaylistMutationResponse>(
    `/api/playlists/${encodePlaylistName(name)}/remove`,
    { song_ids: songIds },
  )
}

/**
 * 将歌单载入播放队列。
 *
 * @param name 歌单名
 * @param options 载入选项
 * @param options.mode replace | append
 * @param options.play 是否立即播放
 * @returns 载入结果
 */
export async function loadPlaylist(
  name: string,
  options: { mode?: PlaylistLoadMode; play?: boolean } = {},
): Promise<PlaylistLoadResponse> {
  const mode = options.mode ?? 'replace'
  const play = options.play ?? false
  const search = new URLSearchParams({
    mode,
    play: play ? 'true' : 'false',
  })
  return apiPost<PlaylistLoadResponse>(
    `/api/playlists/${encodePlaylistName(name)}/load?${search.toString()}`,
  )
}

/**
 * 歌单列表 hook。
 *
 * @returns useQuery 结果
 */
export function usePlaylists(): UseQueryResult<PlaylistSummary[], Error> {
  return useQuery({
    queryKey: playlistKeys.list(),
    queryFn: fetchPlaylists,
  })
}

/**
 * 歌单详情 hook。
 *
 * @param name 歌单名；空时不请求
 * @returns useQuery 结果
 */
export function usePlaylistDetail(
  name: string | null | undefined,
): UseQueryResult<PlaylistDetail, Error> {
  const trimmed = name?.trim() ?? ''
  return useQuery({
    queryKey: playlistKeys.detail(trimmed),
    queryFn: () => fetchPlaylistDetail(trimmed),
    enabled: trimmed.length > 0,
  })
}

/**
 * 创建歌单 mutation。
 *
 * @returns useMutation 结果
 */
export function useCreatePlaylist(): UseMutationResult<
  PlaylistMutationResponse,
  Error,
  PlaylistCreateRequest
> {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: createPlaylist,
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: playlistKeys.all })
    },
  })
}

/**
 * 删除歌单 mutation。
 *
 * @returns useMutation 结果
 */
export function useDeletePlaylist(): UseMutationResult<
  PlaylistMutationResponse,
  Error,
  string
> {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: deletePlaylist,
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: playlistKeys.all })
    },
  })
}

/**
 * 重命名歌单 mutation。
 *
 * @returns useMutation 结果
 */
export function useRenamePlaylist(): UseMutationResult<
  PlaylistMutationResponse,
  Error,
  { name: string; nextName: string }
> {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ name, nextName }) => renamePlaylist(name, nextName),
    onSuccess: async (_data, variables) => {
      await queryClient.invalidateQueries({ queryKey: playlistKeys.all })
      await queryClient.invalidateQueries({
        queryKey: playlistKeys.detail(variables.name),
      })
    },
  })
}

/**
 * 添加歌曲 mutation。
 *
 * @returns useMutation 结果
 */
export function useAddSongsToPlaylist(): UseMutationResult<
  PlaylistMutationResponse,
  Error,
  { name: string; songIds: number[] }
> {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ name, songIds }) => addSongsToPlaylist(name, songIds),
    onSuccess: async (_data, variables) => {
      await queryClient.invalidateQueries({ queryKey: playlistKeys.all })
      await queryClient.invalidateQueries({
        queryKey: playlistKeys.detail(variables.name),
      })
    },
  })
}

/**
 * 移除歌曲 mutation。
 *
 * @returns useMutation 结果
 */
export function useRemoveSongsFromPlaylist(): UseMutationResult<
  PlaylistMutationResponse,
  Error,
  { name: string; songIds: number[] }
> {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ name, songIds }) => removeSongsFromPlaylist(name, songIds),
    onSuccess: async (_data, variables) => {
      await queryClient.invalidateQueries({ queryKey: playlistKeys.all })
      await queryClient.invalidateQueries({
        queryKey: playlistKeys.detail(variables.name),
      })
    },
  })
}

/**
 * 载入歌单到队列 mutation。
 *
 * @returns useMutation 结果
 */
export function useLoadPlaylist(): UseMutationResult<
  PlaylistLoadResponse,
  Error,
  { name: string; mode?: PlaylistLoadMode; play?: boolean }
> {
  return useMutation({
    mutationFn: ({ name, mode, play }) =>
      loadPlaylist(name, {
        ...(mode !== undefined ? { mode } : {}),
        ...(play !== undefined ? { play } : {}),
      }),
  })
}
