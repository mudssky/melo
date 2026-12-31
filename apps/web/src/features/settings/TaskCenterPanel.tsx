import { useQuery } from '@tanstack/react-query'
import {
  Activity,
  ChevronDown,
  ChevronUp,
  ExternalLink,
  RefreshCw,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import { getApiBaseUrl, getApiToken } from '../../api/client'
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

/**
 * 设置页「后台任务与定时调度中心（JobLoom）」卡片：
 * - 展示 JobLoom SQLite 后端健康状态与定时任务摘要；
 * - 支持一键展开同源内嵌控制台 iframe（`layout=embed`，自动同步 Melo 深浅主题）；
 * - 支持在新标签页打开完整独立控制台（`layout=standalone`）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `JSX.Element`
 */
export function TaskCenterPanel() {
  const skinId = useSkinStore((s) => s.skinId)
  const theme = resolveJobloomTheme(skinId)
  const [expanded, setExpanded] = useState(false)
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

  const libraryScan = summary?.schedules.find((s) => s.id === 'library_scan')

  const handleRefresh = () => {
    void refetch()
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
        统一管理曲库定时增量扫描与后续批量/自动刮削任务；在上方「服务端配置与运行态」中修改定时扫描间隔会自动热同步至此处，也可随时在控制台内手动点击「立即运行」。
      </p>

      <div
        className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-lg border px-3 py-2 text-xs"
        style={{
          borderColor: 'var(--border-subtle)',
          background: 'var(--bg-elevated)',
          color: 'var(--text-secondary)',
        }}
      >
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
