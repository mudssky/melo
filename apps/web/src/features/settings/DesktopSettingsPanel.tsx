import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  DownloadCloud,
  ExternalLink,
  MemoryStick,
  Monitor,
  Power,
  RefreshCw,
} from 'lucide-react'
import { useState } from 'react'
import { isTauriDesktop } from '../../api/client'
import {
  checkDesktopUpdate,
  type DesktopWindowMemoryPolicy,
  enterDesktopWebuiTrayMode,
  getDesktopDaemonStatus,
  getDesktopPrefs,
  installDesktopUpdate,
  openDesktopWebuiInBrowser,
  quitDesktopApp,
  restoreDesktopWindow,
  setDesktopCloseToTray,
  setDesktopWindowMemoryPolicy,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { usePlayerStore } from '../player/playerStore'

interface DesktopSettingsPanelProps {
  onNotify: (msg: string) => void
}

interface MemoryPolicyOption {
  value: DesktopWindowMemoryPolicy
  title: string
  badge?: string
  description: string
}

const MEMORY_POLICY_OPTIONS: MemoryPolicyOption[] = [
  {
    value: 'hide_to_tray',
    title: '常驻秒开',
    badge: '默认',
    description:
      '关闭主窗口仅隐藏到托盘，保留 WebView 实例，切回零延迟且不丢页面状态。',
  },
  {
    value: 'idle_destroy_webview',
    title: '闲置自动释放 WebView',
    description:
      '隐藏到托盘超过设定时长后自动销毁主 WebView 释放内存，下次点击托盘按需重建。',
  },
  {
    value: 'destroy_on_close',
    title: '关闭即释放 WebView',
    description:
      '点击关闭按钮立即销毁主 WebView，仅保留轻量 Rust 托盘壳与后台播放服务。',
  },
  {
    value: 'webui_tray_only',
    title: '纯 WebUI 托盘模式',
    description:
      '启动不展示主窗口，直接通过系统浏览器访问当前服务端 WebUI，随时可切回桌面窗口。',
  },
]

const IDLE_MINUTES_PRESETS = [5, 15, 30, 60] as const

function formatPolicyBadge(
  policy: DesktopWindowMemoryPolicy,
  idleMinutes: number,
): string {
  switch (policy) {
    case 'hide_to_tray':
      return '常驻秒开'
    case 'idle_destroy_webview':
      return `闲置 ${idleMinutes} 分钟释放`
    case 'destroy_on_close':
      return '关闭即释放'
    case 'webui_tray_only':
      return '纯 WebUI 托盘模式'
  }
}

/**
 * 桌面端原生壳体设置与窗口内存治理卡片（仅在 Tauri 桌面端渲染，Web 浏览器自动隐藏）：
 * - 显示本机 sidecar daemon 托管状态与端口连通性
 * - 控制「点击主窗口关闭按钮时最小化到系统托盘」与 4 档 WebView 内存治理策略
 * - 提供纯 WebUI 托盘模式切换、系统浏览器直达 WebUI、应用静默更新与一键退出
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function DesktopSettingsPanel({ onNotify }: DesktopSettingsPanelProps) {
  const queryClient = useQueryClient()
  const isDesktop = isTauriDesktop()
  const availableUpdate = useDesktopOfflineStore((s) => s.availableUpdate)
  const setAvailableUpdate = useDesktopOfflineStore((s) => s.setAvailableUpdate)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const [mirrorPrefix, setMirrorPrefix] = useState('')

  const { data: sidecarStatus } = useQuery({
    queryKey: ['desktop-daemon-status'],
    queryFn: getDesktopDaemonStatus,
    enabled: isDesktop,
    staleTime: 10_000,
  })

  const { data: prefs } = useQuery({
    queryKey: ['desktop-prefs'],
    queryFn: getDesktopPrefs,
    enabled: isDesktop,
  })

  const closeToTrayMutation = useMutation({
    mutationFn: (enabled: boolean) => setDesktopCloseToTray(enabled),
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      if (updated) {
        onNotify(
          updated.close_to_tray
            ? '✓ 关闭主窗口时将最小化到系统托盘继续播歌'
            : '✓ 关闭主窗口时将直接退出 Melo',
        )
      }
    },
    onError: (err) => {
      onNotify(
        `保存桌面偏好失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const memoryPolicyMutation = useMutation({
    mutationFn: (params: {
      policy: DesktopWindowMemoryPolicy
      idleDestroyMinutes?: number
      closeLyricsOnWebuiMode?: boolean
    }) =>
      setDesktopWindowMemoryPolicy(params.policy, {
        idleDestroyMinutes: params.idleDestroyMinutes,
        closeLyricsOnWebuiMode: params.closeLyricsOnWebuiMode,
      }),
    onSuccess: (updated) => {
      if (updated) {
        queryClient.setQueryData(['desktop-prefs'], updated)
        onNotify(
          `✓ 已更新窗口内存策略：${formatPolicyBadge(updated.window_memory_policy, updated.idle_destroy_minutes)}`,
        )
      }
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
    },
    onError: (err) => {
      onNotify(
        `保存窗口内存策略失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const openWebuiMutation = useMutation({
    mutationFn: () => openDesktopWebuiInBrowser(),
    onSuccess: (url) => {
      if (url) {
        onNotify(`✓ 已在系统浏览器打开 WebUI（${url}）`)
      }
    },
    onError: (err) => {
      onNotify(
        `打开浏览器 WebUI 失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const enterWebuiModeMutation = useMutation({
    mutationFn: () => enterDesktopWebuiTrayMode(true),
    onSuccess: (updated) => {
      if (updated) {
        queryClient.setQueryData(['desktop-prefs'], updated)
      }
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      onNotify('✓ 已切换至纯 WebUI 省内存模式并在浏览器打开 WebUI')
    },
    onError: (err) => {
      onNotify(
        `切换纯 WebUI 模式失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const restoreDesktopMutation = useMutation({
    mutationFn: () => restoreDesktopWindow(),
    onSuccess: (updated) => {
      if (updated) {
        queryClient.setQueryData(['desktop-prefs'], updated)
      }
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      onNotify('✓ 已切回桌面窗口模式')
    },
    onError: (err) => {
      onNotify(
        `恢复桌面窗口模式失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const checkUpdateMutation = useMutation({
    mutationFn: () => checkDesktopUpdate(mirrorPrefix.trim() || null),
    onSuccess: (info) => {
      if (!info) return
      setAvailableUpdate(info.available ? info : null)
      if (!info.configured) {
        onNotify(`当前版本 v${info.current_version}（尚未配置更新验签公钥）`)
      } else if (info.available && info.version) {
        onNotify(`发现新版本 v${info.version}，可点击一键更新重启`)
      } else {
        onNotify(`✓ 已是最新版本（v${info.current_version}）`)
      }
    },
    onError: (err) => {
      onNotify(
        `检查更新失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const installUpdateMutation = useMutation({
    mutationFn: () => installDesktopUpdate(mirrorPrefix.trim() || null),
    onError: (err) => {
      onNotify(
        `安装更新失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  if (!isDesktop) return null

  const closeToTray = prefs?.close_to_tray ?? true
  const windowMemoryPolicy: DesktopWindowMemoryPolicy =
    prefs?.window_memory_policy ?? 'hide_to_tray'
  const idleDestroyMinutes = prefs?.idle_destroy_minutes ?? 15
  const closeLyricsOnWebuiMode = prefs?.close_lyrics_on_webui_mode ?? false

  return (
    <div className="space-y-4">
      <div
        className="rounded-[10px] border p-4"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="mb-3 flex items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <Monitor
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span className="text-xs font-semibold">桌面端原生集成</span>
          </div>
          {sidecarStatus && (
            <span
              className="font-mono-num rounded-full border px-2 py-0.5 text-[10px]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: sidecarStatus.running
                  ? 'var(--accent-primary)'
                  : 'var(--text-muted)',
              }}
            >
              {sidecarStatus.running ? '本机引擎运行中' : '本机引擎未连接'} ·{' '}
              {sidecarStatus.owns_sidecar ? '托管 Sidecar' : '复用外部实例'}
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center justify-between gap-3">
          <div>
            <div className="text-xs font-medium">
              关闭窗口时最小化到系统托盘
            </div>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              开启后点右上角关闭按钮仅隐藏或按下方策略释放窗口，继续后台播歌；可在托盘菜单彻底退出。
            </p>
          </div>
          <div className="flex items-center gap-2">
            <button
              type="button"
              disabled={closeToTrayMutation.isPending}
              onClick={() => closeToTrayMutation.mutate(!closeToTray)}
              className="melo-pressable rounded-md border px-3 py-1.5 text-xs font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                borderColor: closeToTray
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
                background: closeToTray ? 'var(--accent-soft)' : 'transparent',
                color: closeToTray
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
              }}
            >
              {closeToTray ? '已开启' : '已关闭'}
            </button>
            <button
              type="button"
              onClick={() => void quitDesktopApp()}
              className="melo-pressable inline-flex items-center gap-1 rounded-md border px-2.5 py-1.5 text-xs transition hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <Power className="h-3.5 w-3.5" />
              <span>彻底退出</span>
            </button>
          </div>
        </div>

        {/* Silent Updater & Optional Mirror */}
        <div
          className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t pt-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div className="min-w-0">
            <div className="flex items-center gap-2 text-xs font-medium">
              <span>应用自动更新</span>
              {availableUpdate?.available && availableUpdate.version && (
                <span className="rounded-full bg-rose-500/15 px-2 py-0.5 text-[10px] font-medium text-rose-500">
                  新版本 v{availableUpdate.version}
                </span>
              )}
            </div>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              启动时静默检查 GitHub Releases；可选填写镜像代理前缀加速下载。
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-1.5">
            <input
              type="text"
              value={mirrorPrefix}
              onChange={(e) => setMirrorPrefix(e.target.value)}
              placeholder="可选镜像前缀（如 https://gh-proxy.org/）"
              className="h-7 w-56 rounded-md border px-2 text-[11px] outline-none"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            <button
              type="button"
              disabled={checkUpdateMutation.isPending}
              onClick={() => checkUpdateMutation.mutate()}
              className="melo-pressable inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <RefreshCw
                className={`h-3 w-3 ${checkUpdateMutation.isPending ? 'animate-spin' : ''}`}
              />
              <span>检查更新</span>
            </button>
            {availableUpdate?.available && (
              <button
                type="button"
                disabled={installUpdateMutation.isPending}
                onClick={() => installUpdateMutation.mutate()}
                className="melo-pressable inline-flex h-7 items-center gap-1 rounded-md px-2.5 text-[11px] font-medium disabled:opacity-50"
                style={{ background: 'var(--accent-primary)', color: '#fff' }}
              >
                <DownloadCloud className="h-3 w-3" />
                <span>
                  {installUpdateMutation.isPending
                    ? '下载验签中…'
                    : '一键更新并重启'}
                </span>
              </button>
            )}
          </div>
        </div>
      </div>

      {/* Window & WebView Memory Governance Policy Card */}
      <div
        className="rounded-[10px] border p-4"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2">
            <MemoryStick
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span className="text-xs font-semibold">窗口与内存治理策略</span>
          </div>
          <span
            className="font-mono-num rounded-full border px-2 py-0.5 text-[10px]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--accent-primary)',
            }}
          >
            {formatPolicyBadge(windowMemoryPolicy, idleDestroyMinutes)}
          </span>
        </div>

        <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
          {MEMORY_POLICY_OPTIONS.map((option) => {
            const active = windowMemoryPolicy === option.value
            return (
              <button
                key={option.value}
                type="button"
                disabled={memoryPolicyMutation.isPending}
                aria-pressed={active}
                onClick={() =>
                  memoryPolicyMutation.mutate({
                    policy: option.value,
                    idleDestroyMinutes,
                    closeLyricsOnWebuiMode,
                  })
                }
                className="melo-pressable rounded-lg border p-3 text-left transition hover:bg-[var(--bg-hover)] disabled:opacity-60"
                style={{
                  borderColor: active
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  background: active
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <span
                    className="text-xs font-semibold"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-primary)',
                    }}
                  >
                    {option.title}
                  </span>
                  {option.badge && (
                    <span
                      className="rounded-full px-1.5 py-0.5 text-[10px]"
                      style={{
                        background: 'var(--bg-surface)',
                        color: 'var(--text-muted)',
                      }}
                    >
                      {option.badge}
                    </span>
                  )}
                </div>
                <p
                  className="mt-1 text-[11px] leading-relaxed"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {option.description}
                </p>
              </button>
            )
          })}
        </div>

        {windowMemoryPolicy === 'idle_destroy_webview' && (
          <div
            className="mt-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2"
            style={{
              borderColor: 'var(--border-subtle)',
              background: 'var(--bg-elevated)',
            }}
          >
            <div>
              <div className="text-xs font-medium">闲置自动释放时长</div>
              <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
                主窗口隐藏到托盘超过该时间后自动释放 WebView 渲染内存。
              </p>
            </div>
            <div className="flex items-center gap-1.5">
              {IDLE_MINUTES_PRESETS.map((minutes) => {
                const selected = idleDestroyMinutes === minutes
                return (
                  <button
                    key={minutes}
                    type="button"
                    disabled={memoryPolicyMutation.isPending}
                    aria-pressed={selected}
                    onClick={() =>
                      memoryPolicyMutation.mutate({
                        policy: 'idle_destroy_webview',
                        idleDestroyMinutes: minutes,
                        closeLyricsOnWebuiMode,
                      })
                    }
                    className="melo-pressable font-mono-num rounded-md border px-2.5 py-1 text-[11px] font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
                    style={{
                      borderColor: selected
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      background: selected
                        ? 'var(--accent-soft)'
                        : 'transparent',
                      color: selected
                        ? 'var(--accent-primary)'
                        : 'var(--text-secondary)',
                    }}
                  >
                    {minutes} 分钟
                  </button>
                )
              })}
            </div>
          </div>
        )}

        <div
          className="mt-3 flex flex-wrap items-center justify-between gap-3 border-t pt-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div>
            <div className="text-xs font-medium">
              进入 WebUI 模式时同步关闭桌面歌词窗
            </div>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              开启后切入纯 WebUI 省内存模式时会一并销毁独立透明桌面歌词
              WebView。
            </p>
          </div>
          <button
            type="button"
            disabled={memoryPolicyMutation.isPending}
            aria-pressed={closeLyricsOnWebuiMode}
            onClick={() =>
              memoryPolicyMutation.mutate({
                policy: windowMemoryPolicy,
                idleDestroyMinutes,
                closeLyricsOnWebuiMode: !closeLyricsOnWebuiMode,
              })
            }
            className="melo-pressable rounded-md border px-3 py-1.5 text-xs font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
            style={{
              borderColor: closeLyricsOnWebuiMode
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
              background: closeLyricsOnWebuiMode
                ? 'var(--accent-soft)'
                : 'transparent',
              color: closeLyricsOnWebuiMode
                ? 'var(--accent-primary)'
                : 'var(--text-secondary)',
            }}
          >
            {closeLyricsOnWebuiMode ? '已开启' : '已关闭'}
          </button>
        </div>

        {outputTarget === 'browser' && (
          <div
            className="mt-3 flex items-start gap-2 rounded-lg border px-3 py-2 text-[11px]"
            style={{
              borderColor: 'rgba(245, 158, 11, 0.45)',
              background: 'rgba(245, 158, 11, 0.08)',
              color: '#d97706',
            }}
          >
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0" />
            <span>
              当前出声通道为「浏览器 &lt;audio&gt;」：音乐播放期间不会销毁主
              WebView，触发关闭或切换 WebUI
              模式时将自动降级为仅隐藏窗口以免断播。
            </span>
          </div>
        )}

        <div
          className="mt-3 flex flex-wrap items-center justify-between gap-2 border-t pt-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <p className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
            桌面端与当前活跃服务端 WebUI
            共享同一曲库与会话，可随时在托盘菜单一键互切。
          </p>
          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={openWebuiMutation.isPending}
              onClick={() => openWebuiMutation.mutate()}
              className="melo-pressable inline-flex items-center gap-1 rounded-md border px-2.5 py-1.5 text-xs transition hover:bg-[var(--bg-hover)] disabled:opacity-50"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <ExternalLink className="h-3.5 w-3.5" />
              <span>在浏览器打开 WebUI</span>
            </button>
            {windowMemoryPolicy === 'webui_tray_only' ? (
              <button
                type="button"
                disabled={restoreDesktopMutation.isPending}
                onClick={() => restoreDesktopMutation.mutate()}
                className="melo-pressable inline-flex items-center gap-1 rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                style={{ background: 'var(--accent-primary)', color: '#fff' }}
              >
                <span>切换回桌面窗口模式</span>
              </button>
            ) : (
              <button
                type="button"
                disabled={enterWebuiModeMutation.isPending}
                onClick={() => enterWebuiModeMutation.mutate()}
                className="melo-pressable inline-flex items-center gap-1 rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                style={{ background: 'var(--accent-primary)', color: '#fff' }}
              >
                <span>立即切换至纯 WebUI 省内存模式</span>
              </button>
            )}
          </div>
        </div>
      </div>
    </div>
  )
}
