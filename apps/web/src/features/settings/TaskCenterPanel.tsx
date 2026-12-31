import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  RefreshCw,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import {
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'
import { SKIN_PRESETS, type SkinId, useSkinStore } from '../theme/skinStore'

interface JobloomHealthSnapshot {
  service_name: string
  backend_mode: string
  degraded: boolean
  degraded_reason?: string | null
  leadership: string
}

interface JobloomScheduleItem {
  id: string
  name: string
  interval_seconds?: number | null
  cron_expr?: string | null
  paused: boolean
  enabled: boolean
  last_status?: string | null
}

type SongScrapeAction = components['schemas']['SongScrapeAction']

interface TaskCenterPanelProps {
  onNotify?: (msg: string) => void
}

/**
 * 将 Melo 当前皮肤 ID 映射为 JobLoom 控制台支持的外观主题。
 *
 * # 参数
 * - `skinId`：当前生效的 Melo 皮肤 ID
 *
 * # 返回值
 * - `'light' | 'dark'`：JobLoom 控制台主题参数
 */
export function resolveJobloomTheme(skinId: SkinId): 'light' | 'dark' {
  const preset = SKIN_PRESETS.find((item) => item.id === skinId)
  return preset?.mode === 'dark' ? 'dark' : 'light'
}

/**
 * 拼装 JobLoom 控制台入口 URL（绝不通过 URL 传递凭据）。
 *
 * # 参数
 * - `baseUrl`：Melo Daemon 基础地址（同源时为空字符串）
 * - `layout`：`'embed'`（顶部页签，嵌入宿主）或 `'standalone'`（独立侧栏）
 * - `theme`：`'light' | 'dark'`
 *
 * # 返回值
 * - `string`：带末尾斜杠挂载前缀的完整入口 URL
 */
export function buildJobloomConsoleUrl(
  baseUrl: string,
  layout: 'embed' | 'standalone',
  theme: 'light' | 'dark',
): string {
  const trimmed = baseUrl.trim().replace(/\/+$/, '')
  const prefix = trimmed ? `${trimmed}/_jobloom/` : '/_jobloom/'
  return `${prefix}?layout=${layout}&theme=${theme}&lang=zh-CN`
}

function buildJobloomApiPrefix(baseUrl: string): string {
  const trimmed = baseUrl.trim().replace(/\/+$/, '')
  return trimmed ? `${trimmed}/_jobloom/api/v1` : '/_jobloom/api/v1'
}

async function fetchJobloomJson<T>(path: string): Promise<T> {
  const headers: Record<string, string> = { Accept: 'application/json' }
  const token = getApiToken().trim()
  if (token) {
    headers.Authorization = `Bearer ${token}`
  }
  const resp = await fetch(`${buildJobloomApiPrefix(getApiBaseUrl())}${path}`, {
    method: 'GET',
    credentials: 'include',
    headers,
  })
  if (!resp.ok) {
    throw new Error(`HTTP ${resp.status}`)
  }
  return (await resp.json()) as T
}

function formatScheduleCadence(schedule: JobloomScheduleItem): string {
  if (schedule.paused) return '已暂停（可手动触发）'
  if (schedule.cron_expr) return `Cron: ${schedule.cron_expr}`
  const secs = schedule.interval_seconds ?? 0
  if (secs > 0 && secs % 60 === 0) {
    return `每 ${secs / 60} 分钟`
  }
  if (secs > 0) return `每 ${secs} 秒`
  return '已启用'
}

function formatReviewReason(reason: string): string {
  switch (reason) {
    case 'version_conflict':
      return '版本冲突（Live / Remix / 翻唱）'
    case 'insufficient_corroboration':
      return '仅标题命中，缺少艺人/时长印证'
    case 'medium_confidence':
      return '匹配置信度偏低'
    default:
      return reason
  }
}

/**
 * 设置页「后台任务与定时调度中心（JobLoom）」卡片：
 * - 展示 JobLoom SQLite 后端健康状态与定时任务摘要；
 * - 展示被置信度/版本冲突护栏拦截的「待人工复核」曲目并支持一键标记纯音乐、重刮或忽略锁定；
 * - 支持一键展开同源内嵌控制台 iframe（`layout=embed`，自动同步 Melo 深浅主题）；
 * - 支持在新标签页打开完整独立控制台（`layout=standalone`）。
 *
 * # 参数
 * - `onNotify`：可选通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TaskCenterPanel({ onNotify }: TaskCenterPanelProps) {
  const queryClient = useQueryClient()
  const skinId = useSkinStore((s) => s.skinId)
  const theme = resolveJobloomTheme(skinId)
  const [expanded, setExpanded] = useState(false)
  const [reviewsOpen, setReviewsOpen] = useState(false)
  const [reloadNonce, setReloadNonce] = useState(0)

  const baseUrl = getApiBaseUrl()
  const hasRemoteBaseUrl = baseUrl.trim().length > 0

  const embedUrl = useMemo(
    () => buildJobloomConsoleUrl(baseUrl, 'embed', theme),
    [baseUrl, theme],
  )
  const standaloneUrl = useMemo(
    () => buildJobloomConsoleUrl(baseUrl, 'standalone', theme),
    [baseUrl, theme],
  )

  const {
    data: summary,
    isLoading,
    isError,
    refetch,
  } = useQuery({
    queryKey: ['jobloom-summary', baseUrl],
    queryFn: async () => {
      const [health, schedulesResp] = await Promise.all([
        fetchJobloomJson<JobloomHealthSnapshot>('/health'),
        fetchJobloomJson<{ schedules: JobloomScheduleItem[] }>('/schedules'),
      ])
      return {
        health,
        schedules: schedulesResp.schedules ?? [],
      }
    },
    staleTime: 15_000,
    retry: false,
  })

  const { data: reviewsData, refetch: refetchReviews } = useQuery({
    queryKey: ['scrape-reviews', baseUrl],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/scrape/reviews', {
        params: { query: { limit: 30 } },
      })
      return unwrapApiData(resp)
    },
    staleTime: 20_000,
    retry: false,
  })

  const songStateMutation = useMutation({
    mutationFn: async (input: { songId: number; action: SongScrapeAction }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/scrape/songs/{id}/state', {
        params: { path: { id: input.songId } },
        body: { action: input.action },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (_res, vars) => {
      void queryClient.invalidateQueries({ queryKey: ['scrape-reviews'] })
      void queryClient.invalidateQueries({ queryKey: ['jobloom-summary'] })
      const label =
        vars.action === 'mark_instrumental'
          ? '已标记为纯音乐，后续跳过歌词补全'
          : vars.action === 'dismiss_review'
            ? '已忽略并锁定，不再自动刮削'
            : '已重新高优入队刮削'
      onNotify?.(`✓ ${label}`)
    },
    onError: (err) => {
      onNotify?.(
        `操作失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const libraryScan = summary?.schedules.find((s) => s.id === 'library_scan')
  const reviewCount = reviewsData?.total ?? 0
  const reviewItems = reviewsData?.items ?? []

  const handleRefresh = () => {
    void refetch()
    void refetchReviews()
    if (expanded) {
      setReloadNonce((n) => n + 1)
    }
  }

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2 font-semibold">
          <Activity
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>后台任务与定时调度中心（JobLoom）</span>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {summary?.health && (
            <span
              className="font-mono-num rounded-full border px-2.5 py-0.5 text-[11px]"
              style={{
                borderColor: summary.health.degraded
                  ? 'rgba(245, 158, 11, 0.5)'
                  : 'var(--signal-exclusive)',
                background: summary.health.degraded
                  ? 'rgba(245, 158, 11, 0.1)'
                  : 'var(--signal-exclusive-soft)',
                color: summary.health.degraded
                  ? '#d97706'
                  : 'var(--signal-exclusive)',
              }}
            >
              {summary.health.backend_mode.toUpperCase()} ·{' '}
              {summary.health.degraded ? '已降级' : '运行正常'}
            </span>
          )}
          <button
            type="button"
            onClick={handleRefresh}
            className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs transition hover:opacity-85"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-elevated)',
              color: 'var(--text-secondary)',
            }}
          >
            <RefreshCw className="h-3.5 w-3.5" />
            <span>刷新</span>
          </button>
          <a
            href={standaloneUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="inline-flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs transition hover:opacity-85"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-elevated)',
              color: 'var(--text-secondary)',
            }}
          >
            <ExternalLink className="h-3.5 w-3.5" />
            <span>独立窗口打开</span>
          </a>
          <button
            type="button"
            onClick={() => setExpanded((v) => !v)}
            className="inline-flex items-center gap-1 rounded-md px-3 py-1 text-xs font-medium transition hover:opacity-90"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            {expanded ? (
              <>
                <ChevronUp className="h-3.5 w-3.5" />
                <span>收起控制台</span>
              </>
            ) : (
              <>
                <ChevronDown className="h-3.5 w-3.5" />
                <span>展开内嵌控制台</span>
              </>
            )}
          </button>
        </div>
      </div>

      <p className="mb-3 text-xs" style={{ color: 'var(--text-secondary)' }}>
        统一管理曲库定时增量扫描、自动刮削巡检与歌单一键批量补全批次；高置信度曲目按只补缺落盘，低置信度或版本冲突曲目将安全停留在待复核列表。
      </p>

      <div
        className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-elevated)',
          color: 'var(--text-secondary)',
        }}
      >
        <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
          {isLoading ? (
            <span>正在加载 JobLoom 任务中心状态…</span>
          ) : isError ? (
            <span>
              暂无法读取任务中心摘要（如当前为未登录状态，请先完成解锁登录）。
            </span>
          ) : (
            <>
              <span>
                已注册调度：
                <strong style={{ color: 'var(--text-primary)' }}>
                  {summary?.schedules.length ?? 0}
                </strong>{' '}
                项
              </span>
              {libraryScan && (
                <span>
                  曲库定时增量扫描：
                  <strong style={{ color: 'var(--text-primary)' }}>
                    {formatScheduleCadence(libraryScan)}
                  </strong>
                </span>
              )}
            </>
          )}
        </div>

        <button
          type="button"
          onClick={() => setReviewsOpen((v) => !v)}
          className="inline-flex items-center gap-1 rounded-md border px-2 py-0.5 text-[11px] hover:bg-[var(--bg-hover)]"
          style={{
            borderColor:
              reviewCount > 0
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
            background: reviewCount > 0 ? 'var(--accent-soft)' : undefined,
            color:
              reviewCount > 0
                ? 'var(--accent-primary)'
                : 'var(--text-secondary)',
          }}
        >
          <span>待人工复核（{reviewCount}）</span>
          {reviewsOpen ? (
            <ChevronUp className="h-3 w-3" />
          ) : (
            <ChevronDown className="h-3 w-3" />
          )}
        </button>
      </div>

      {reviewsOpen && (
        <div
          className="mt-2.5 space-y-2 rounded-lg border p-3 text-xs"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-elevated)',
          }}
        >
          {reviewItems.length === 0 ? (
            <p style={{ color: 'var(--text-muted)' }}>
              当前没有待人工复核的曲目。
            </p>
          ) : (
            reviewItems.map((item) => (
              <div
                key={item.song_id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-md border px-2.5 py-2"
                style={{
                  borderColor: 'var(--border-subtle)',
                  background: 'var(--bg-surface)',
                }}
              >
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="truncate font-medium">{item.title}</span>
                    {item.artist && (
                      <span style={{ color: 'var(--text-secondary)' }}>
                        · {item.artist}
                      </span>
                    )}
                    {item.candidate && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'rgba(245, 158, 11, 0.14)',
                          color: '#d97706',
                        }}
                      >
                        {formatReviewReason(item.candidate.reason)} ·{' '}
                        {Math.round(item.candidate.match_score * 100)}%
                      </span>
                    )}
                  </div>
                  {item.candidate && (
                    <div
                      className="mt-0.5 truncate text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      候选：{item.candidate.title ?? '未知标题'}
                      {item.candidate.artist
                        ? ` - ${item.candidate.artist}`
                        : ''}
                      {item.candidate.album
                        ? `《${item.candidate.album}》`
                        : ''}
                      （{item.candidate.plugin_name}）
                    </div>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-1">
                  <button
                    type="button"
                    disabled={songStateMutation.isPending}
                    onClick={() =>
                      songStateMutation.mutate({
                        songId: item.song_id,
                        action: 'mark_instrumental',
                      })
                    }
                    className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    纯音乐
                  </button>
                  <button
                    type="button"
                    disabled={songStateMutation.isPending}
                    onClick={() =>
                      songStateMutation.mutate({
                        songId: item.song_id,
                        action: 'retry_now',
                      })
                    }
                    className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    重刮
                  </button>
                  <button
                    type="button"
                    disabled={songStateMutation.isPending}
                    onClick={() =>
                      songStateMutation.mutate({
                        songId: item.song_id,
                        action: 'dismiss_review',
                      })
                    }
                    className="rounded border px-2 py-1 text-[11px] hover:bg-[var(--bg-hover)]"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-muted)',
                    }}
                  >
                    忽略锁定
                  </button>
                </div>
              </div>
            ))
          )}
        </div>
      )}

      {expanded && (
        <div className="mt-3 space-y-2">
          {hasRemoteBaseUrl && (
            <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
              提示：当前配置了远端 Daemon
              地址，若浏览器未携带目标站点会话，可在控制台右上角「访问权限」中填写当前站点
              Bearer Token（仅驻留本页内存，不会经 URL 传输）。
            </p>
          )}
          <div
            className="overflow-hidden rounded-lg border"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-elevated)',
            }}
          >
            <iframe
              key={`${embedUrl}:${reloadNonce}`}
              title="JobLoom 任务中心"
              src={embedUrl}
              style={{
                display: 'block',
                width: '100%',
                height: '640px',
                border: 0,
                colorScheme: theme,
              }}
            />
          </div>
        </div>
      )}
    </div>
  )
}
