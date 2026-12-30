import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { LibraryMaintenanceModal } from './LibraryMaintenanceModal'

vi.mock('./LibraryRootsPanel', () => ({
  LibraryRootsPanel: () => <div data-testid="mock-roots-panel">Roots</div>,
}))

vi.mock('./DuplicatesWorkspacePanel', () => ({
  DuplicatesWorkspacePanel: ({
    onOpenRootsTab,
  }: {
    onOpenRootsTab?: () => void
  }) => (
    <div data-testid="mock-duplicates-panel">
      <button type="button" onClick={onOpenRootsTab}>
        去目录管理
      </button>
    </div>
  ),
}))

vi.mock('./OrganizePathsPanel', () => ({
  OrganizePathsPanel: ({ onOpenRootsTab }: { onOpenRootsTab?: () => void }) => (
    <div data-testid="mock-organize-panel">
      <button type="button" onClick={onOpenRootsTab}>
        去解锁路径整理
      </button>
    </div>
  ),
}))

vi.mock('./TagDictionaryPanel', () => ({
  TagDictionaryPanel: () => (
    <div data-testid="mock-tags-panel">TagDictionary</div>
  ),
}))

describe('LibraryMaintenanceModal', () => {
  it('renders nothing when closed and supports switching tabs & Escape close when open', () => {
    const onClose = vi.fn()
    const { rerender } = render(
      <LibraryMaintenanceModal
        open={false}
        onClose={onClose}
        onNotify={vi.fn()}
      />,
    )
    expect(screen.queryByRole('dialog')).toBeNull()

    rerender(
      <LibraryMaintenanceModal
        open
        initialTab="roots"
        onClose={onClose}
        onNotify={vi.fn()}
      />,
    )
    expect(screen.getByRole('dialog')).toBeTruthy()
    expect(screen.getByTestId('mock-roots-panel')).toBeTruthy()

    // 切换到「声学指纹与跨格式查重」标签页
    fireEvent.click(
      screen.getByRole('button', { name: '声学指纹与跨格式查重' }),
    )
    expect(screen.getByTestId('mock-duplicates-panel')).toBeTruthy()

    // 从只读引导按钮一键切回「目录与后台扫描」
    fireEvent.click(screen.getByRole('button', { name: '去目录管理' }))
    expect(screen.getByTestId('mock-roots-panel')).toBeTruthy()

    // 切换到「路径整理」标签页并测试只读引导回跳
    fireEvent.click(screen.getByRole('button', { name: '路径整理' }))
    expect(screen.getByTestId('mock-organize-panel')).toBeTruthy()
    fireEvent.click(screen.getByRole('button', { name: '去解锁路径整理' }))
    expect(screen.getByTestId('mock-roots-panel')).toBeTruthy()

    // 切换到「标签词典」标签页
    fireEvent.click(screen.getByRole('button', { name: '标签词典' }))
    expect(screen.getByTestId('mock-tags-panel')).toBeTruthy()

    // 按 Escape 关闭弹窗
    fireEvent.keyDown(window, { key: 'Escape' })
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
