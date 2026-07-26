import { useQuery } from '@tanstack/react-query'

import { apiGet } from './client'
import type { ApiResponse, HealthResponse } from './types'

/** 系统配置 query key，便于失效与复用。 */
export const systemConfigQueryKey = ['system', 'config'] as const

/** 当前鉴权主体 query key。 */
export const systemMeQueryKey = ['system', 'me'] as const

/** `/api/system/me` 的 data。 */
export type MeSnapshot = {
  role: 'admin' | 'listener' | string
  auth_enabled: boolean
}

/**
 * daemon 公开配置快照（`/api/system/config` 的 data 形态）。
 * 后端按 section 返回嵌套 JSON，前端按对象树只读展示。
 */
export type SystemConfigSnapshot = Record<string, unknown>

/**
 * 拉取脱敏后的生效配置。
 *
 * @returns 配置 section 树
 */
export async function fetchSystemConfig(): Promise<SystemConfigSnapshot> {
  return apiGet<SystemConfigSnapshot>('/api/system/config')
}

/**
 * TanStack Query：只读系统配置。
 *
 * @returns useQuery 结果（data 为配置树）
 */
export function useSystemConfig() {
  return useQuery({
    queryKey: systemConfigQueryKey,
    queryFn: fetchSystemConfig,
    retry: false,
    staleTime: 30_000,
  })
}

/**
 * 拉取当前 token 角色。
 *
 * @returns MeSnapshot
 */
export async function fetchMe(): Promise<MeSnapshot> {
  return apiGet<MeSnapshot>('/api/system/me')
}

/**
 * TanStack Query：当前鉴权角色（失败时视为未知，不重试风暴）。
 *
 * @returns useQuery 结果
 */
export function useMe() {
  return useQuery({
    queryKey: systemMeQueryKey,
    queryFn: fetchMe,
    retry: false,
    staleTime: 30_000,
  })
}

/**
 * 是否具备写库/整理等 admin 能力（服务端仍强制）。
 *
 * @param role 角色字符串
 * @returns admin 或鉴权关闭场景下 true
 */
export function isAdminRole(role: string | undefined | null): boolean {
  if (!role) {
    return true
  }
  return role === 'admin'
}

/**
 * 对指定 base URL 发起健康检查（不依赖当前 client 默认 base）。
 *
 * 用于设置页「测试连接」：允许在保存前探测草稿地址。
 *
 * @param baseUrl 目标 daemon base URL（可为空字符串表示相对路径）
 * @returns 解包后的 HealthResponse
 */
export async function probeHealth(baseUrl: string): Promise<HealthResponse> {
  const normalizedBase = baseUrl.trim().replace(/\/$/, '')
  const path = '/api/system/health'
  const url = normalizedBase ? `${normalizedBase}${path}` : path

  const response = await fetch(url, {
    method: 'GET',
    headers: {
      Accept: 'application/json',
    },
  })

  if (!response.ok) {
    throw new Error(`HTTP ${response.status}`)
  }

  const body = (await response.json()) as ApiResponse<HealthResponse>
  if (body.code !== 0) {
    throw new Error(body.msg || `API error ${body.code}`)
  }
  return body.data as HealthResponse
}
