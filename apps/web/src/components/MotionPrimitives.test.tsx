import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { DrawerShell, PopoverShell, RangeSlider } from './MotionPrimitives'

afterEach(() => {
  cleanup()
})

describe('MotionPrimitives 交互行为', () => {
  it('RangeSlider 开启 commitOnRelease 时拖拽仅预览、松手才提交一次 Seek', () => {
    const onCommit = vi.fn()
    const onDragChange = vi.fn()
    render(
      <RangeSlider
        value={10}
        max={200}
        commitOnRelease
        onCommit={onCommit}
        onDragChange={onDragChange}
        ariaLabel="播放进度"
      />,
    )

    const input = screen.getByLabelText('播放进度')
    fireEvent.pointerDown(input)
    fireEvent.change(input, { target: { value: '60' } })
    fireEvent.change(input, { target: { value: '120' } })
    expect(onCommit).not.toHaveBeenCalled()
    expect(onDragChange).toHaveBeenLastCalledWith(true, 120)

    fireEvent.pointerUp(input)
    expect(onCommit).toHaveBeenCalledTimes(1)
    expect(onCommit).toHaveBeenCalledWith(120)
    expect(onDragChange).toHaveBeenLastCalledWith(false, 120)
  })

  it('RangeSlider 支持滚轮按步进调节并正确钳位边界', () => {
    const onChange = vi.fn()
    render(
      <RangeSlider
        value={98}
        max={100}
        wheelStep={5}
        onChange={onChange}
        ariaLabel="音量"
      />,
    )

    const input = screen.getByLabelText('音量')
    fireEvent.wheel(input, { deltaY: -100 })
    expect(onChange).toHaveBeenLastCalledWith(100)

    fireEvent.wheel(input, { deltaY: 100 })
    expect(onChange).toHaveBeenLastCalledWith(93)
  })

  it('DrawerShell 与 PopoverShell 点击外部遮罩可关闭', () => {
    const closeDrawer = vi.fn()
    const closePopover = vi.fn()
    render(
      <>
        <DrawerShell open onClose={closeDrawer} ariaLabel="当前播放列表">
          <div>drawer body</div>
        </DrawerShell>
        <PopoverShell open onClose={closePopover} ariaLabel="音频与流状态">
          <div>popover body</div>
        </PopoverShell>
      </>,
    )

    fireEvent.click(screen.getByLabelText('关闭当前播放列表遮罩'))
    expect(closeDrawer).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByLabelText('关闭音频与流状态'))
    expect(closePopover).toHaveBeenCalledTimes(1)
  })
})
