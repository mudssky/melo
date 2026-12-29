import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { computeMiniRingOffset, MiniPlayer } from './MiniPlayer'
import { usePlayerStore } from './playerStore'

function renderMiniPlayer(onRestore?: () => void) {
  const qc = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  return render(
    <QueryClientProvider client={qc}>
      <MiniPlayer onRestore={onRestore} />
    </QueryClientProvider>,
  )
}

describe('MiniPlayer capsule & in-place playlist expansion', () => {
  beforeEach(() => {
    usePlayerStore.setState({
      tracks: [
        { id: 1, title: '晴天', artist: '周杰伦', durationSeconds: 200 },
        { id: 2, title: '夜曲', artist: '周杰伦', durationSeconds: 220 },
      ],
      currentIndex: 0,
      isPlaying: true,
      positionSeconds: 100,
      durationSeconds: 200,
    })
    useDesktopOfflineStore.setState({
      miniMode: true,
      miniPlaylistExpanded: false,
      desktopLyricsOpen: false,
      desktopLyricsLocked: false,
    })
  })

  it('进度环 offset 按播放进度线性收敛', () => {
    const start = computeMiniRingOffset(0, 200)
    const mid = computeMiniRingOffset(100, 200)
    const end = computeMiniRingOffset(200, 200)
    expect(start).toBeGreaterThan(mid)
    expect(mid).toBeCloseTo(start / 2, 3)
    expect(end).toBeCloseTo(0, 3)
  })

  it('静默态展示曲目/歌词，悬浮态切换快捷播控并支持原地展开播放列表与还原主窗', () => {
    const onRestore = vi.fn()
    const { container } = renderMiniPlayer(onRestore)

    // 静默态可见曲目与艺人
    expect(screen.getByText(/晴天 · 周杰伦/)).toBeTruthy()

    // 悬浮进入胶囊显示快捷播控按钮
    const root = container.firstElementChild as HTMLElement
    fireEvent.mouseEnter(root)
    expect(screen.getByLabelText('暂停')).toBeTruthy()
    expect(screen.getByLabelText('播放列表')).toBeTruthy()

    // 点击播放列表展开原地列表并切换曲目
    fireEvent.click(screen.getByLabelText('播放列表'))
    expect(screen.getByText('当前播放列表（2 首）')).toBeTruthy()
    fireEvent.click(screen.getByText('夜曲'))
    expect(usePlayerStore.getState().currentIndex).toBe(1)

    // 点击还原按钮触发主窗口还原回调
    fireEvent.click(screen.getByLabelText('还原主窗口'))
    expect(onRestore).toHaveBeenCalledTimes(1)
  })
})
