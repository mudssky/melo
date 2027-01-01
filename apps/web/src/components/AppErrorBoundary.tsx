import {
  AlertTriangle,
  HardDrive,
  Power,
  RefreshCw,
  RotateCcw,
} from 'lucide-react'
import { Component, type ErrorInfo, type ReactNode } from 'react'
import { isTauriDesktop, setApiBaseUrl, setApiToken } from '../api/client'
import {
  reloadDesktopWindow,
  restartDesktopApp,
  setDesktopConnectionMode,
} from '../desktop/bridge'
import { isChunkLoadError, tryOneShotChunkReload } from './chunkPreloadRecovery'

interface AppErrorBoundaryProps {
  children: ReactNode
  /** 可选重载回调（主要用于测试注入，默认 `window.location.reload`）。 */
  onReload?: () => void
}

interface AppErrorBoundaryState {
  error: Error | null
  isChunkError: boolean
}

/**
 * 全局顶层错误边界：
 * - 拦截任意 React 子树渲染异常与懒加载分包 404 异常，彻底杜绝整页白屏；
 * - 命中热部署分包失效时先尝试一次性自动刷新（带冷却防死循环），若仍在冷却期则提示用户一键刷新；
 * - 普通运行时错误提供「尝试恢复界面」与「重新加载页面」双操作，并折叠展示技术报错详情便于排查。
 */
export class AppErrorBoundary extends Component<
  AppErrorBoundaryProps,
  AppErrorBoundaryState
> {
  override state: AppErrorBoundaryState = {
    error: null,
    isChunkError: false,
  }

  static getDerivedStateFromError(error: unknown): AppErrorBoundaryState {
    const normalized =
      error instanceof Error
        ? error
        : new Error(typeof error === 'string' ? error : '页面发生未知渲染异常')
    return {
      error: normalized,
      isChunkError: isChunkLoadError(error),
    }
  }

  override componentDidCatch(error: Error, info: ErrorInfo): void {
    console.error('[Melo ErrorBoundary]', error, info.componentStack)
    if (isChunkLoadError(error) && typeof window !== 'undefined') {
      const reload = this.props.onReload ?? (() => window.location.reload())
      tryOneShotChunkReload(window.sessionStorage, reload)
    }
  }

  private handleReload = () => {
    if (this.props.onReload) {
      this.props.onReload()
      return
    }
    if (isTauriDesktop()) {
      void reloadDesktopWindow()
      return
    }
    if (typeof window !== 'undefined') {
      window.location.reload()
    }
  }

  private handleSwitchLocal = () => {
    void setDesktopConnectionMode('local', null)
      .catch(() => null)
      .finally(() => {
        setApiBaseUrl('')
        setApiToken('')
        void reloadDesktopWindow()
      })
  }

  private handleRestartApp = () => {
    void restartDesktopApp()
  }

  private handleRecover = () => {
    this.setState({ error: null, isChunkError: false })
  }

  override render(): ReactNode {
    const { error, isChunkError } = this.state
    if (!error) {
      return this.props.children
    }

    return (
      <div
        role="alert"
        className="flex min-h-screen w-full items-center justify-center p-6"
        style={{
          background: 'var(--bg-canvas, #f6f5f1)',
          color: 'var(--text-primary, #18202c)',
        }}
      >
        <div
          className="w-full max-w-md rounded-2xl border p-6 shadow-xl"
          style={{
            background: 'var(--bg-surface, #ffffff)',
            borderColor: 'var(--border-strong, rgba(15, 23, 42, 0.14))',
          }}
        >
          <div className="flex items-start gap-3">
            <div
              className="flex h-10 w-10 shrink-0 items-center justify-center rounded-xl"
              style={{
                background: 'rgba(245, 158, 11, 0.14)',
                color: '#d97706',
              }}
            >
              <AlertTriangle className="h-5 w-5" />
            </div>
            <div className="min-w-0 flex-1">
              <h1 className="text-base font-semibold">
                {isChunkError
                  ? '检测到服务端已更新版本'
                  : '页面渲染遇到了一点问题'}
              </h1>
              <p
                className="mt-1.5 text-xs leading-relaxed"
                style={{ color: 'var(--text-secondary, #475569)' }}
              >
                {isChunkError
                  ? '当前浏览器仍缓存着旧版资源分包，刷新页面即可加载最新界面，不影响服务端曲库与播放数据。'
                  : '已拦截异常并阻止页面白屏，你可以尝试直接恢复界面或重新加载页面。'}
              </p>
            </div>
          </div>

          <div className="mt-5 flex flex-wrap items-center gap-2.5">
            <button
              type="button"
              onClick={this.handleReload}
              className="inline-flex h-9 items-center gap-1.5 rounded-lg px-4 text-xs font-medium text-white transition hover:opacity-90"
              style={{ background: 'var(--accent-primary, #2563eb)' }}
            >
              <RefreshCw className="h-3.5 w-3.5" />
              <span>重新加载页面</span>
            </button>
            {!isChunkError && (
              <button
                type="button"
                onClick={this.handleRecover}
                className="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3.5 text-xs font-medium transition hover:bg-black/5"
                style={{
                  borderColor: 'var(--border-subtle, rgba(15, 23, 42, 0.12))',
                  color: 'var(--text-primary, #18202c)',
                }}
              >
                <RotateCcw className="h-3.5 w-3.5" />
                <span>尝试恢复界面</span>
              </button>
            )}
            {isTauriDesktop() && (
              <>
                <button
                  type="button"
                  onClick={this.handleSwitchLocal}
                  className="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3.5 text-xs font-medium transition hover:bg-black/5"
                  style={{
                    borderColor: 'var(--border-subtle, rgba(15, 23, 42, 0.12))',
                    color: 'var(--text-primary, #18202c)',
                  }}
                >
                  <HardDrive className="h-3.5 w-3.5" />
                  <span>切回本机模式</span>
                </button>
                <button
                  type="button"
                  onClick={this.handleRestartApp}
                  className="inline-flex h-9 items-center gap-1.5 rounded-lg border px-3.5 text-xs font-medium transition hover:bg-black/5"
                  style={{
                    borderColor: 'var(--border-subtle, rgba(15, 23, 42, 0.12))',
                    color: 'var(--text-primary, #18202c)',
                  }}
                >
                  <Power className="h-3.5 w-3.5" />
                  <span>重启 Melo</span>
                </button>
              </>
            )}
          </div>

          <details
            className="mt-4 rounded-lg border px-3 py-2 text-[11px]"
            style={{
              background: 'var(--bg-canvas, #f8fafc)',
              borderColor: 'var(--border-subtle, rgba(15, 23, 42, 0.08))',
              color: 'var(--text-muted, #64748b)',
            }}
          >
            <summary className="cursor-pointer select-none font-medium">
              查看错误详情
            </summary>
            <pre className="mt-2 max-h-40 overflow-auto whitespace-pre-wrap break-all font-mono text-[10.5px]">
              {error.message || String(error)}
            </pre>
          </details>
        </div>
      </div>
    )
  }
}
