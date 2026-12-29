import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Monitor, Power } from 'lucide-react'
import { isTauriDesktop } from '../../api/client'
import {
  getDesktopDaemonStatus,
  getDesktopPrefs,
  quitDesktopApp,
  setDesktopCloseToTray,
} from '../../desktop/bridge'

interface DesktopSettingsPanelProps {
  onNotify: (msg: string) => void
}

/**
 * 桌面端原生壳体设置卡片（仅在 Tauri 桌面端渲染，Web 浏览器自动隐藏）：
 * - 显示本机 sidecar daemon 托管状态与端口连通性
 * - 控制「点击主窗口关闭按钮时最小化到系统托盘」行为
 * - 提供一键完全退出进程按钮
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

  if (!isDesktop) return null

  const closeToTray = prefs?.close_to_tray ?? true

  return (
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
          <div className="text-xs font-medium">关闭窗口时最小化到系统托盘</div>
          <p
            className="mt-0.5 text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            开启后点右上角关闭按钮仅隐藏窗口并继续后台播歌；可在托盘菜单彻底退出。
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
    </div>
  )
}
