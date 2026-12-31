import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  AppMotionProvider,
  CollapsibleSection,
  DrawerShell,
  ModalShell,
  PopoverShell,
  RangeSlider,
} from './MotionPrimitives'

afterEach(() => {
  cleanup()
})

describe('MotionPrimitives 交互行为', () => {
  it('RangeSlider 开启 commitOnRelease 时拖拽仅预览、松手才提交一次 Seek', () => {
    const onCommit = vi.fn()
    const onDragChange = vi.fn()
    render(
      <AppMotionProvider>
        <RangeSlider
          value={10}
          max={200}
          commitOnRelease
          onCommit={onCommit}
          onDragChange={onDragChange}
          ariaLabel="播放进度"
        />
      </AppMotionProvider>,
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
      <AppMotionProvider>
        <RangeSlider
          value={98}
          max={100}
          wheelStep={5}
          onChange={onChange}
          ariaLabel="音量"
        />
      </AppMotionProvider>,
    )

    const input = screen.getByLabelText('音量')
    fireEvent.wheel(input, { deltaY: -100 })
    expect(onChange).toHaveBeenLastCalledWith(100)

    fireEvent.wheel(input, { deltaY: 100 })
    expect(onChange).toHaveBeenLastCalledWith(93)
  })

  it('DrawerShell、ModalShell 与 PopoverShell 点击外部遮罩与 Esc 可关闭', () => {
    const closeDrawer = vi.fn()
    const closePopover = vi.fn()
    const closeModal = vi.fn()
    render(
      <AppMotionProvider>
        <DrawerShell open onClose={closeDrawer} ariaLabel="当前播放列表">
          <div>drawer body</div>
        </DrawerShell>
        <PopoverShell
          open
          onClose={closePopover}
          ariaLabel="音频与流状态"
          origin="bottom-center"
        >
          <div>popover body</div>
        </PopoverShell>
        <ModalShell open onClose={closeModal} ariaLabel="测试弹窗">
          <div>modal body</div>
        </ModalShell>
      </AppMotionProvider>,
    )

    fireEvent.click(screen.getByLabelText('关闭当前播放列表遮罩'))
    expect(closeDrawer).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByLabelText('关闭音频与流状态'))
    expect(closePopover).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByLabelText('关闭测试弹窗遮罩'))
    expect(closeModal).toHaveBeenCalledTimes(1)

    fireEvent.keyDown(window, { key: 'Escape' })
    expect(closeModal).toHaveBeenCalledTimes(2)
  })

  it('顶层 Esc 消费栈按打开先后逐层关闭，不穿透底层 window 监听', () => {
    const closeDrawer = vi.fn()
    const closeModal = vi.fn()
    const lowerWindowEsc = vi.fn()
    const onWindowKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') lowerWindowEsc()
    }
    window.addEventListener('keydown', onWindowKey)

    try {
      const { rerender } = render(
        <AppMotionProvider>
          <DrawerShell open onClose={closeDrawer} ariaLabel="播放页外观">
            <div>drawer</div>
          </DrawerShell>
          <ModalShell open onClose={closeModal} ariaLabel="刮削弹窗">
            <div>modal</div>
          </ModalShell>
        </AppMotionProvider>,
      )

      // 首次 Esc 仅关闭栈顶 Modal，不穿透到 Drawer 和底层 window
      fireEvent.keyDown(window, { key: 'Escape' })
      expect(closeModal).toHaveBeenCalledTimes(1)
      expect(closeDrawer).not.toHaveBeenCalled()
      expect(lowerWindowEsc).not.toHaveBeenCalled()

      // Modal 关闭后再次 Esc 仅关闭 Drawer，依然不穿透到底层 window
      rerender(
        <AppMotionProvider>
          <DrawerShell open onClose={closeDrawer} ariaLabel="播放页外观">
            <div>drawer</div>
          </DrawerShell>
          <ModalShell open={false} onClose={closeModal} ariaLabel="刮削弹窗">
            <div>modal</div>
          </ModalShell>
        </AppMotionProvider>,
      )
      fireEvent.keyDown(window, { key: 'Escape' })
      expect(closeDrawer).toHaveBeenCalledTimes(1)
      expect(lowerWindowEsc).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener('keydown', onWindowKey)
    }
  })

  it('CollapsibleSection 按 open 状态展开或隐藏子内容', () => {
    const { rerender } = render(
      <AppMotionProvider>
        <CollapsibleSection open={false}>
          <div>hidden section</div>
        </CollapsibleSection>
      </AppMotionProvider>,
    )
    expect(screen.queryByText('hidden section')).toBeNull()

    rerender(
      <AppMotionProvider>
        <CollapsibleSection open>
          <div>hidden section</div>
        </CollapsibleSection>
      </AppMotionProvider>,
    )
    expect(screen.getByText('hidden section')).toBeInTheDocument()
  })
})
