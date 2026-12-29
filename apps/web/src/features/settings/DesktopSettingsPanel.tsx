import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { DownloadCloud, Monitor, Power, RefreshCw } from 'lucide-react'
import { useState } from 'react'
import { isTauriDesktop } from '../../api/client'
import {
  checkDesktopUpdate,
  getDesktopDaemonStatus,
  getDesktopPrefs,
  installDesktopUpdate,
  quitDesktopApp,
  setDesktopCloseToTray,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'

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
  const availableUpdate = useDesktopOfflineStore((s) => s.availableUpdate)
  const setAvailableUpdate = useDesktopOfflineStore((s) => s.setAvailableUpdate)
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
  )
}
