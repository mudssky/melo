import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { computeActiveDanmaku, DanmakuOverlay } from './DanmakuOverlay'

describe('DanmakuOverlay', () => {
  const sample = [
    { time: 2.0, mode: 1, size: 25, color: '#FFFFFF', text: '前排打卡' },
    { time: 5.0, mode: 5, size: 25, color: '#FF0000', text: '高能预警' },
    { time: 20.0, mode: 1, size: 25, color: '#00FF00', text: '很久以后' },
  ]

  it('selects only danmaku within the active playback window', () => {
    const active = computeActiveDanmaku(sample, 6.0, 8.5, 5)
    expect(active.map((a) => a.item.text)).toEqual(['前排打卡', '高能预警'])
    expect(active[1].isFixedTop).toBe(true)
  })

  it('renders danmaku texts when enabled and hides when disabled', () => {
    const { rerender } = render(
      <DanmakuOverlay items={sample} positionSeconds={6.0} isPlaying enabled />,
    )
    expect(screen.getByText('前排打卡')).toBeTruthy()
    expect(screen.getByText('高能预警')).toBeTruthy()
    expect(screen.queryByText('很久以后')).toBeNull()

    rerender(
      <DanmakuOverlay
        items={sample}
        positionSeconds={6.0}
        isPlaying
        enabled={false}
      />,
    )
    expect(screen.queryByLabelText('弹幕层')).toBeNull()
  })
})
