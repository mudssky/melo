import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import { VolumePopoverButton } from './VolumePopoverButton'

describe('VolumePopoverButton', () => {
  it('opens vertical volume popover on click and closes on Escape', () => {
    const onChangeVolume = vi.fn()
    const onToggleMute = vi.fn()

    render(
      <VolumePopoverButton
        volume={72}
        muted={false}
        onChangeVolume={onChangeVolume}
        onToggleMute={onToggleMute}
      />,
    )

    const trigger = screen.getByRole('button', { name: '音量调节' })
    expect(screen.queryByRole('dialog', { name: '音量调节浮窗' })).toBeNull()

    fireEvent.click(trigger)
    expect(screen.getByRole('dialog', { name: '音量调节浮窗' })).toBeTruthy()
    expect(screen.getByText('72%')).toBeTruthy()

    const slider = screen.getByRole('slider', { name: '音量滑块' })
    fireEvent.keyDown(slider, { key: 'ArrowUp' })
    expect(onChangeVolume).toHaveBeenCalledWith(77)

    const muteBtn = screen.getByRole('button', { name: '静音' })
    fireEvent.click(muteBtn)
    expect(onToggleMute).toHaveBeenCalledTimes(1)

    fireEvent.keyDown(window, { key: 'Escape' })
    expect(screen.queryByRole('dialog', { name: '音量调节浮窗' })).toBeNull()
  })

  it('adjusts volume on wheel over the button without opening popover', () => {
    const onChangeVolume = vi.fn()

    render(
      <VolumePopoverButton
        volume={50}
        muted={false}
        onChangeVolume={onChangeVolume}
        onToggleMute={vi.fn()}
      />,
    )

    const trigger = screen.getByRole('button', { name: '音量调节' })
    fireEvent.wheel(trigger, { deltaY: -100 })
    expect(onChangeVolume).toHaveBeenCalledWith(55)

    fireEvent.wheel(trigger, { deltaY: 100 })
    expect(onChangeVolume).toHaveBeenCalledWith(45)
  })
})
