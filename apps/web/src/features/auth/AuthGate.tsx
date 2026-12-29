import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { KeyRound, Lock, ShieldCheck } from 'lucide-react'
import { type ReactNode, useState } from 'react'
import {
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  setLoginToken,
  unwrapApiData,
} from '../../api/client'

interface AuthGateProps {
  children: ReactNode
  onAuthenticated?: () => void
}

/**
 * 自托管认证门禁：
 * - 查询免鉴权接口 `GET /api/auth/status`；
 * - 当服务端开启鉴权且当前浏览器尚未解锁时，展示静态 Token 登录页；
 * - 提交后调用 `POST /api/auth/session` 换取 `HttpOnly; SameSite=Lax` Cookie（不在 URL 中暴露明文 token）；
 * - 本机 loopback 免登或已持有效 Cookie/Bearer 时透明放行。
 *
 * # 参数
 * - `children`：解锁后渲染的主界面
 * - `onAuthenticated`：解锁成功后的可选回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function AuthGate({ children, onAuthenticated }: AuthGateProps) {
  const queryClient = useQueryClient()
  const [token, setToken] = useState('')
  const [errorMsg, setErrorMsg] = useState<string | null>(null)

  const { data: authStatus, isLoading } = useQuery({
    queryKey: ['auth-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/auth/status')
      return unwrapApiData(resp)
    },
    retry: false,
    refetchInterval: () => (getApiToken() ? 20 * 60_000 : false),
  })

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

  if (isLoading) {
    return (
      <div
        className="flex h-dvh w-screen items-center justify-center text-xs"
        style={{ background: 'var(--bg-canvas)', color: 'var(--text-muted)' }}
      >
        正在连接 Melo 服务…
      </div>
    )
  }

  // 服务关闭鉴权、已通过认证或暂时无法连接服务端（放行以便去设置页改地址）时直接渲染主界面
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

        <p
          className="mt-4 text-[11px] leading-relaxed"
          style={{ color: 'var(--text-muted)' }}
        >
          解锁后将签发 HttpOnly 会话 Cookie（有效期 30
          天），音频流与封面请求不再 在 URL 中暴露明文令牌。
        </p>
      </div>
    </main>
  )
}
