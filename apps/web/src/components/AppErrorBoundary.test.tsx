import { fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { AppErrorBoundary } from './AppErrorBoundary'
import { CHUNK_RELOAD_STORAGE_KEY } from './chunkPreloadRecovery'

function ThrowingChild({
  shouldThrow,
  message,
}: {
  shouldThrow: boolean
  message: string
}) {
  if (shouldThrow) {
    throw new Error(message)
  }
  return <div>正常内容</div>
}

describe('AppErrorBoundary', () => {
  let consoleErrorSpy: ReturnType<typeof vi.spyOn>

  beforeEach(() => {
    window.sessionStorage.removeItem(CHUNK_RELOAD_STORAGE_KEY)
    consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {})
  })

  afterEach(() => {
    consoleErrorSpy.mockRestore()
  })

  it('catches runtime render error, prevents blank screen, and supports recovery', () => {
    const onReload = vi.fn()
    const { rerender } = render(
      <AppErrorBoundary onReload={onReload}>
        <ThrowingChild shouldThrow message="boom-render-error" />
      </AppErrorBoundary>,
    )

    expect(screen.getByRole('alert')).toBeTruthy()
    expect(screen.getByText('页面渲染遇到了一点问题')).toBeTruthy()
    expect(screen.getByText('boom-render-error')).toBeTruthy()

    rerender(
      <AppErrorBoundary onReload={onReload}>
        <ThrowingChild shouldThrow={false} message="" />
      </AppErrorBoundary>,
    )
    fireEvent.click(screen.getByRole('button', { name: '尝试恢复界面' }))
    expect(screen.getByText('正常内容')).toBeTruthy()
    expect(onReload).not.toHaveBeenCalled()
  })

  it('detects stale chunk load error and shows update guidance with reload button', () => {
    const onReload = vi.fn()
    // 预置冷却时间戳，验证即使跳过自动刷新也会优雅展示手动刷新提示而非白屏
    window.sessionStorage.setItem(CHUNK_RELOAD_STORAGE_KEY, String(Date.now()))

    render(
      <AppErrorBoundary onReload={onReload}>
        <ThrowingChild
          shouldThrow
          message="Failed to fetch dynamically imported module: /assets/LibraryMaintenanceModal-old.js"
        />
      </AppErrorBoundary>,
    )

    expect(screen.getByText('检测到服务端已更新版本')).toBeTruthy()
    expect(screen.queryByRole('button', { name: '尝试恢复界面' })).toBeNull()
    fireEvent.click(screen.getByRole('button', { name: '重新加载页面' }))
    expect(onReload).toHaveBeenCalledTimes(1)
  })
})
