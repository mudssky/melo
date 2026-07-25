import { useQuery } from '@tanstack/react-query'

import { apiGet } from './client'
import type { HealthResponse } from './types'

/** 健康检查 query key，便于失效与复用。 */
export const healthQueryKey = ['system', 'health'] as const

/**
 * 拉取 daemon 健康状态。
 *
 * @returns 解包后的 HealthResponse
 */
export async function fetchHealth(): Promise<HealthResponse> {
  return apiGet<HealthResponse>('/api/system/health')
}

/**
 * TanStack Query 健康检查样例 hook。
 *
 * @returns useQuery 结果（data 为 HealthResponse）
 */
export function useHealth() {
  return useQuery({
    queryKey: healthQueryKey,
    queryFn: fetchHealth,
    retry: false,
    staleTime: 10_000,
  })
}
