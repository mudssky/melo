import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { TrackGroupBar } from './TrackTable'

describe('TrackGroupBar', () => {
  it('switches group modes and toggles collapse-all button when grouped', () => {
    const onChangeGroupMode = vi.fn()
    const onToggleCollapseAll = vi.fn()

    const { rerender } = render(
      <TrackGroupBar
        groupMode="flat"
        onChangeGroupMode={onChangeGroupMode}
        groupCount={0}
        allCollapsed={false}
        onToggleCollapseAll={onToggleCollapseAll}
      />,
    )

    // 平铺模式下不展示全部折叠按钮
    expect(screen.queryByRole('button', { name: /全部折叠/ })).toBeNull()

    fireEvent.click(screen.getByRole('button', { name: '按专辑' }))
    expect(onChangeGroupMode).toHaveBeenCalledWith('album')

    fireEvent.click(screen.getByRole('button', { name: '按艺人' }))
    expect(onChangeGroupMode).toHaveBeenCalledWith('artist')

    // 切入分组模式且有分组时展示全部折叠按钮
    rerender(
      <TrackGroupBar
        groupMode="album"
        onChangeGroupMode={onChangeGroupMode}
        groupCount={3}
        allCollapsed={false}
        onToggleCollapseAll={onToggleCollapseAll}
      />,
    )

    const collapseBtn = screen.getByRole('button', { name: /全部折叠/ })
    fireEvent.click(collapseBtn)
    expect(onToggleCollapseAll).toHaveBeenCalledTimes(1)

    // 全部折叠后按钮切换为「全部展开」
    rerender(
      <TrackGroupBar
        groupMode="album"
        onChangeGroupMode={onChangeGroupMode}
        groupCount={3}
        allCollapsed
        onToggleCollapseAll={onToggleCollapseAll}
      />,
    )
    expect(screen.getByRole('button', { name: /全部展开/ })).toBeTruthy()
  })

  it('respects allowedModes for artist detail view (flat | album only)', () => {
    render(
      <TrackGroupBar
        groupMode="flat"
        onChangeGroupMode={vi.fn()}
        allowedModes={['flat', 'album']}
      />,
    )

    expect(screen.getByRole('button', { name: '平铺' })).toBeTruthy()
    expect(screen.getByRole('button', { name: '按专辑' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: '按艺人' })).toBeNull()
  })
})
