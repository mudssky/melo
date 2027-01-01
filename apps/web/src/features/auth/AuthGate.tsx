import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { KeyRound, Lock, ShieldCheck } from 'lucide-react'
import { type ReactNode, useEffect, useState } from 'react'
import {
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  isTauriDesktop,
  setApiBaseUrl,
  setApiToken,
  setLoginToken,
  unwrapApiData,
} from '../../api/client'
import { getDesktopDaemonBaseUrl, getDesktopPrefs } from '../../desktop/bridge'

/** 启动探活硬超时（毫秒）：避免服务端不可达或网络挂起时无限停在连接页。 */
export const AUTH_GATE_TIMEOUT_MS = 3000

interface AuthGateProps {
  children: ReactNode
  onAuthenticated?: () => void
  onOpenSettings?: () => void
}

/**
 * 在 Tauri 桌面端首次探测前同步 `desktop.json` 中的连接模式与凭据，
 * 避免 `localStorage` 为空或陈旧导致首屏请求打向错误目标。
 */
async function syncDesktopTargetBeforeProbe(): Promise<void> {
  if (!isTauriDesktop()) return
  try {
    const prefs = await getDesktopPrefs()
    if (!prefs) return
    if (prefs.connection_mode === 'remote' && prefs.active_profile_id) {
      const active = prefs.remote_profiles.find(
        (p) => p.id === prefs.active_profile_id,
      )
      if (active) {
        setApiBaseUrl(active.base_url)
        setApiToken(active.token)
        return
      }
    }
    const localUrl = await getDesktopDaemonBaseUrl()
    if (localUrl) {
      setApiBaseUrl(localUrl)
    }
    setApiToken('')
  } catch {
    // 本地 IPC 异常时回退既有 localStorage，不阻塞启动
  }
}

/**
 * 自托管认证门禁：
 * - 桌面端先同步 `desktop.json` 连接目标，再以 3 秒硬超时查询免鉴权接口 `GET /api/auth/status`；
 * - 网络异常或超时直接放行进入主界面（由离线横幅与诊断卡片接管，离线缓存曲目仍可直接听歌）；
 * - 当服务端开启鉴权且当前尚未解锁时展示静态 Token 登录页（桌面端同时提供「跳过并前往设置」出口）；
 * - 本机 loopback 免登或已持有效 Cookie/Bearer 时透明放行。
 *
 * # 参数
 * - `children`：解锁后渲染的主界面
 * - `onAuthenticated`：解锁成功后的可选回调
 * - `onOpenSettings`：跳过登录/连接直接前往设置页的可选回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function AuthGate({
  children,
  onAuthenticated,
  onOpenSettings,
}: AuthGateProps) {
  const queryClient = useQueryClient()
  const [token, setToken] = useState('')
  const [errorMsg, setErrorMsg] = useState<string | null>(null)
  const [bypassed, setBypassed] = useState(false)
  const [slowConnecting, setSlowConnecting] = useState(false)

  const { data: authStatus, isLoading } = useQuery({
    queryKey: ['auth-status'],
    networkMode: 'always',
    queryFn: async () => {
      await syncDesktopTargetBeforeProbe()
      const api = createApiClient()
      const controller = new AbortController()
      const timer = window.setTimeout(
        () => controller.abort(),
        AUTH_GATE_TIMEOUT_MS,
      )
      try {
        const resp = await api.GET('/api/auth/status', {
          signal: controller.signal,
        })
        return unwrapApiData(resp)
      } finally {
        window.clearTimeout(timer)
      }
    },
    retry: false,
    refetchInterval: () => (getApiToken() ? 20 * 60_000 : false),
  })

  useEffect(() => {
    if (!isLoading) {
      setSlowConnecting(false)
      return
    }
    const timer = window.setTimeout(() => setSlowConnecting(true), 1200)
    return () => window.clearTimeout(timer)
  }, [isLoading])

  const loginMutation = useMutation({
    mutationFn: async (rawToken: string) => {
      const api = createApiClient()
      const resp = await api.POST('/api/auth/session', {
        body: { token: rawToken.trim() },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (_, rawToken) => {
      // 仅同源登录依赖 HttpOnly Cookie；跨站连接仍需显式 Bearer。
      const remote =
        new URL(getApiBaseUrl() || '/', window.location.href).origin !==
        window.location.origin
      setLoginToken(remote ? rawToken : '')
      setToken('')
      setErrorMsg(null)
      void queryClient.invalidateQueries()
      onAuthenticated?.()
    },
    onError: (err) => {
      setErrorMsg(
        err instanceof Error ? err.message : '访问令牌无效，请检查后重试',
      )
    },
  })

  if (bypassed) {
    return <>{children}</>
  }

  if (isLoading) {
    const currentTarget = getApiBaseUrl()
    return (
      <div
        className="flex h-dvh w-screen flex-col items-center justify-center gap-3 p-4 text-xs"
        style={{ background: 'var(--bg-canvas)', color: 'var(--text-muted)' }}
      >
        <div>正在连接 Melo 服务…</div>
        {currentTarget && (
          <div className="font-mono text-[11px] opacity-75">
            {currentTarget}
          </div>
        )}
        {slowConnecting && (
          <button
            type="button"
            onClick={() => {
              setBypassed(true)
              onOpenSettings?.()
            }}
            className="mt-1 rounded-md border px-3 py-1.5 text-[11px] transition hover:bg-black/5"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            跳过并进入主界面
          </button>
        )}
      </div>
    )
  }

  // 服务关闭鉴权、已通过认证或暂时无法连接服务端（超时/断网放行，由离线横幅与诊断卡片接管）时直接渲染主界面
  if (!authStatus?.auth_enabled || authStatus.authenticated) {
    return <>{children}</>
  }

  return (
    <main
      className="flex h-dvh w-screen items-center justify-center p-4"
      style={{ background: 'var(--bg-canvas)', color: 'var(--text-primary)' }}
    >
      <div
        className="w-full max-w-sm rounded-2xl border p-6 shadow-sm"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="mb-5 flex items-center gap-3">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-[#1a1c20] text-[#e0a85c]">
            <Lock className="h-5 w-5" />
          </div>
          <div>
            <h1 className="text-base font-semibold">解锁 Melo 自托管音乐库</h1>
            <p className="text-xs" style={{ color: 'var(--text-secondary)' }}>
              输入个人访问令牌（MELO_API_TOKEN）以建立安全会话
            </p>
          </div>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (!token.trim()) return
            loginMutation.mutate(token)
          }}
          className="space-y-3"
        >
          <label className="flex flex-col gap-1.5">
            <span
              className="flex items-center gap-1.5 text-xs font-medium"
              style={{ color: 'var(--text-secondary)' }}
            >
              <KeyRound className="h-3.5 w-3.5" />
              <span>访问令牌</span>
            </span>
            <input
              type="password"
              autoComplete="current-password"
              value={token}
              onChange={(e) => setToken(e.target.value)}
              placeholder="粘贴服务端 MELO_API_TOKEN"
              className="h-9 w-full rounded-lg border px-3 text-sm outline-none focus:border-[var(--accent-primary)]"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </label>

          {errorMsg && (
            <div className="rounded-lg border border-red-400/40 bg-red-500/10 px-3 py-2 text-xs text-red-500">
              {errorMsg}
            </div>
          )}

          <button
            type="submit"
            disabled={loginMutation.isPending || !token.trim()}
            className="flex h-9 w-full items-center justify-center gap-1.5 rounded-lg text-xs font-medium transition disabled:opacity-50"
            style={{
              background: 'var(--text-primary)',
              color: 'var(--bg-surface)',
            }}
          >
            <ShieldCheck className="h-4 w-4" />
            <span>{loginMutation.isPending ? '正在验证…' : '解锁并进入'}</span>
          </button>
        </form>

        {isTauriDesktop() && (
          <button
            type="button"
            onClick={() => {
              setBypassed(true)
              onOpenSettings?.()
            }}
            className="mt-3 w-full rounded-lg border py-2 text-xs transition hover:bg-black/5"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            跳过并前往设置（切换服务端 / 离线模式）
          </button>
        )}

        <p
          className="mt-4 text-[11px] leading-relaxed"
          style={{ color: 'var(--text-muted)' }}
        >
          解锁后将签发 HttpOnly 会话 Cookie（有效期 30
          天），音频流与封面请求不再在 URL 中暴露明文令牌。
        </p>
      </div>
    </main>
  )
}
