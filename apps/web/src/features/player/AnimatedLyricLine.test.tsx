import { act, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { TimedLyricLine } from '../../lib/lyrics'
import { useActiveLyricIndex } from './AnimatedLyricLine'
import { AudioSpectrumCanvas } from './AudioSpectrumCanvas'
import * as audioAnalyser from './audioAnalyser'

function ActiveLyricIndexProbe({
  lines,
  onRender,
}: {
  lines: readonly TimedLyricLine[]
  onRender: () => void
}) {
  onRender()
  const idx = useActiveLyricIndex(true, true, lines, 0)
  return <div data-testid="idx">{idx}</div>
}

describe('useActiveLyricIndex 低频切行隔离', () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
  })

  it('同一句歌词播放期间不重复触发父组件重渲染，仅在跨行时更新一次', () => {
    vi.useFakeTimers()
    let currentTime = 1.0
    vi.spyOn(audioAnalyser, 'getLivePlaybackSeconds').mockImplementation(
      () => currentTime,
    )

    const lines = [
      { timestampSeconds: 0, text: '第一句' },
      { timestampSeconds: 5, text: '第二句' },
      { timestampSeconds: 10, text: '第三句' },
    ]
    let renderCount = 0

    render(
      <ActiveLyricIndexProbe
        lines={lines}
        onRender={() => {
          renderCount += 1
        }}
      />,
    )
    expect(screen.getByTestId('idx').textContent).toBe('0')
    const initialRenders = renderCount

    // 停留在第一句内经过 2 秒（20 次 100ms 采样），绝不触发任何额外 React 重渲染
    currentTime = 3.5
    act(() => {
      vi.advanceTimersByTime(2000)
    })
    expect(renderCount).toBe(initialRenders)
    expect(screen.getByTestId('idx').textContent).toBe('0')

    // 跨入第二句时仅触发 1 次重渲染
    currentTime = 5.2
    act(() => {
      vi.advanceTimersByTime(150)
    })
    expect(screen.getByTestId('idx').textContent).toBe('1')
    expect(renderCount).toBe(initialRenders + 1)
  })
})

describe('AudioSpectrumCanvas ResizeObserver 缓存尺寸', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('多帧渲染期间不再每帧重复调用 getBoundingClientRect()', () => {
    const rafQueue: FrameRequestCallback[] = []
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((cb) => {
      rafQueue.push(cb)
      return rafQueue.length
    })
    vi.spyOn(window, 'cancelAnimationFrame').mockImplementation(() => {})

    const createGradSpy = vi.fn(() => ({ addColorStop: vi.fn() }))
    const fillSpy = vi.fn()
    const rectPathSpy = vi.fn()
    const mockCtx = {
      setTransform: vi.fn(),
      clearRect: vi.fn(),
      save: vi.fn(),
      restore: vi.fn(),
      beginPath: vi.fn(),
      moveTo: vi.fn(),
      lineTo: vi.fn(),
      bezierCurveTo: vi.fn(),
      quadraticCurveTo: vi.fn(),
      closePath: vi.fn(),
      fill: fillSpy,
      stroke: vi.fn(),
      rect: rectPathSpy,
      roundRect: vi.fn(),
      createLinearGradient: createGradSpy,
      fillStyle: '',
      strokeStyle: '',
      lineWidth: 1,
      lineCap: 'round',
      lineJoin: 'round',
      shadowBlur: 0,
      shadowColor: '',
      globalAlpha: 1,
    } as unknown as CanvasRenderingContext2D

    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(mockCtx)
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockReturnValue({
        width: 640,
        height: 120,
        top: 0,
        left: 0,
        right: 640,
        bottom: 120,
        x: 0,
        y: 0,
        toJSON: () => ({}),
      })

    render(
      <AudioSpectrumCanvas
        styleType="fine-bars"
        isPlaying
        active
        colors={['#111', '#222', '#333']}
      />,
    )

    // 连续推进 5 帧 rAF
    for (let i = 0; i < 5; i += 1) {
      const cb = rafQueue.shift()
      cb?.(i * 16)
    }

    // 仅在初始化时测量 1 次，5 帧渲染中零额外 getBoundingClientRect 调用
    expect(rectSpy).toHaveBeenCalledTimes(1)
    // 渐变对象仅在首帧按高度+色板缓存建 1 批（5 个），后续 4 帧零重复创建
    expect(createGradSpy).toHaveBeenCalledTimes(5)
    // fine-bars 合并 4 档透明度批量 fill：5 帧累计不超过 20 次 fill，远低于逐根绘制的 ~880 次
    expect(rectPathSpy.mock.calls.length).toBeGreaterThanOrEqual(5 * 100)
    expect(fillSpy.mock.calls.length).toBeLessThanOrEqual(20)
  })
})
