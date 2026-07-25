import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import type { ReactElement, ReactNode } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import { AppShell } from '@/app/AppShell'

/**
 * 测试包装：提供 Query + Router 上下文。
 *
 * @param props 子节点
 * @returns 包装后的节点
 */
function TestProviders({ children }: { children: ReactNode }) {
  const client = new QueryClient({
    defaultOptions: {
      queries: {
        retry: false,
      },
    },
  })

  return (
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/library']}>{children}</MemoryRouter>
    </QueryClientProvider>
  )
}

/**
 * 渲染带测试上下文的组件。
 *
 * @param ui 待渲染节点
 * @returns Testing Library 结果
 */
function renderWithProviders(ui: ReactElement) {
  return render(ui, { wrapper: TestProviders })
}

describe('AppShell', () => {
  it('渲染壳布局且不崩溃', () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        Promise.resolve({
          ok: true,
          json: async () => ({
            code: 0,
            msg: 'ok',
            data: { status: 'ok', instance_id: 'test-instance' },
          }),
        }),
      ),
    )

    renderWithProviders(
      <AppShell>
        <div>主内容占位</div>
      </AppShell>,
    )

    expect(screen.getByTestId('app-shell')).toBeInTheDocument()
    expect(screen.getByText('Melo')).toBeInTheDocument()
    expect(screen.getByText('Library')).toBeInTheDocument()
    expect(screen.getByText('Playlists')).toBeInTheDocument()
    expect(screen.getByText('Settings')).toBeInTheDocument()
    expect(screen.getByText('主内容占位')).toBeInTheDocument()
    expect(screen.getByTestId('player-bar-placeholder')).toBeInTheDocument()
  })
})
