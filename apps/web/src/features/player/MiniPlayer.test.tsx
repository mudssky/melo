import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { computeMiniRingOffset, MiniPlayer } from './MiniPlayer'
import { usePlayerStore } from './playerStore'

const mockSetDesktopLyricsOpen = vi.fn().mockResolvedValue({
  mini_mode: true,
  mini_playlist_expanded: false,
  desktop_lyrics_open: true,
  desktop_lyrics_locked: false,
})
const mockSetDesktopLyricsLocked = vi.fn().mockResolvedValue({
  mini_mode: true,
  mini_playlist_expanded: false,
  desktop_lyrics_open: true,
  desktop_lyrics_locked: true,
})
const mockSetDesktopMiniPlaylistExpanded = vi.fn().mockResolvedValue(null)
const mockSetDesktopMiniEdgeHidden = vi.fn().mockResolvedValue(null)
const mockExitDesktopMiniMode = vi.fn().mockResolvedValue(null)
const mockSnapDesktopMiniWindow = vi.fn().mockResolvedValue(undefined)
const mockStartDesktopWindowDrag = vi.fn().mockResolvedValue(undefined)
const mockQuitDesktopApp = vi.fn().mockResolvedValue(undefined)

vi.mock('../../api/client', () => ({
  buildSongArtworkUrl: (id: number) => `http://127.0.0.1:38123/art/${id}`,
  createApiClient: () => ({ PATCH: vi.fn() }),
  isTauriDesktop: () => true,
  unwrapApiData: <T,>(v: T) => v,
}))

vi.mock('../../desktop/bridge', () => ({
  attachDesktopDragRegion: (
    el: HTMLElement | null,
    opts?: { enabled?: boolean; onDragStart?: () => void },
  ) => {
    if (!el || opts?.enabled === false) return () => {}
    const handler = (e: MouseEvent) => {
      if (e.button === 0) {
        opts?.onDragStart?.()
        void mockStartDesktopWindowDrag(e)
      }
    }
    el.addEventListener('mousedown', handler)
    return () => el.removeEventListener('mousedown', handler)
  },
  exitDesktopMiniMode: () => mockExitDesktopMiniMode(),
  quitDesktopApp: () => mockQuitDesktopApp(),
  setDesktopLyricsLocked: (locked: boolean) =>
    mockSetDesktopLyricsLocked(locked),
  setDesktopLyricsOpen: (open: boolean) => mockSetDesktopLyricsOpen(open),
  setDesktopMiniEdgeHidden: (hidden: boolean) =>
    mockSetDesktopMiniEdgeHidden(hidden),
  setDesktopMiniPlaylistExpanded: (expanded: boolean) =>
    mockSetDesktopMiniPlaylistExpanded(expanded),
  snapDesktopMiniWindow: () => mockSnapDesktopMiniWindow(),
}))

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

describe('MiniPlayer capsule, desktop-native controls & lyrics overlay control', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    usePlayerStore.setState({
      outputTarget: 'desktop-native',
      tracks: [
        { id: 1, title: '晴天', artist: '周杰伦', durationSeconds: 200 },
        { id: 2, title: '夜曲', artist: '周杰伦', durationSeconds: 220 },
      ],
      currentIndex: 0,
      isPlaying: true,
      positionSeconds: 100,
      durationSeconds: 200,
      floatingLyricsOpen: false,
    })
    useDesktopOfflineStore.setState({
      miniMode: true,
      miniPlaylistExpanded: false,
      miniDockedRight: false,
      miniEdgeHidden: false,
      desktopLyricsOpen: false,
      desktopLyricsLocked: false,
    })
  })

  afterEach(() => {
    cleanup()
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

    // 支持播停、上/下一首与进度条 Seek（与 desktop-native 引擎一致走 playerStore）
    fireEvent.click(screen.getByLabelText('暂停'))
    expect(usePlayerStore.getState().isPlaying).toBe(false)
    fireEvent.click(screen.getByLabelText('播放'))
    expect(usePlayerStore.getState().isPlaying).toBe(true)

    const slider = screen.getByLabelText('迷你播放器进度')
    fireEvent.change(slider, { target: { value: '145' } })
    expect(usePlayerStore.getState().positionSeconds).toBe(145)
    expect(usePlayerStore.getState().seekRequest?.seconds).toBe(145)

    // 点击播放列表展开原地列表并切换曲目
    fireEvent.click(screen.getByLabelText('播放列表'))
    expect(screen.getByText('当前播放列表（2 首）')).toBeTruthy()
    fireEvent.click(screen.getByText('夜曲'))
    expect(usePlayerStore.getState().currentIndex).toBe(1)

    // 点击上一首切回第一首
    fireEvent.click(screen.getByLabelText('上一首'))
    expect(usePlayerStore.getState().currentIndex).toBe(0)

    // 点击还原按钮触发主窗口还原回调
    fireEvent.click(screen.getByLabelText('还原主窗口'))
    expect(onRestore).toHaveBeenCalledTimes(1)
  })

  it('歌词与穿透锁按钮通过 useLyricsOverlayControl 控制独立桌面歌词窗口，不触碰旧 floatingLyricsOpen', () => {
    const { container } = renderMiniPlayer()
    const root = container.firstElementChild as HTMLElement
    fireEvent.mouseEnter(root)

    // 开启独立桌面歌词窗口
    fireEvent.click(screen.getByLabelText('桌面歌词'))
    expect(mockSetDesktopLyricsOpen).toHaveBeenCalledWith(true)
    expect(useDesktopOfflineStore.getState().desktopLyricsOpen).toBe(true)
    expect(usePlayerStore.getState().floatingLyricsOpen).toBe(false)

    // 独立桌面歌词开启后出现锁定穿透按钮并支持切换
    const lockBtn = screen.getByLabelText('锁定桌面歌词穿透')
    fireEvent.click(lockBtn)
    expect(mockSetDesktopLyricsLocked).toHaveBeenCalledWith(true)
    expect(useDesktopOfflineStore.getState().desktopLyricsLocked).toBe(true)
  })

  it('挂载设置透明画布、支持胶囊原生拖拽，并在贴靠右边缘时自动隐藏且鼠标滑过呼出', () => {
    vi.useFakeTimers()
    try {
      useDesktopOfflineStore.setState({
        miniMode: true,
        miniPlaylistExpanded: false,
        miniDockedRight: true,
        miniEdgeHidden: false,
      })
      const { container } = renderMiniPlayer()
      expect(document.documentElement.dataset.transparentWindow).toBe('true')

      // 按下胶囊空白/歌名区触发原生窗口拖拽
      const lyricText = screen.getByText(/晴天 · 周杰伦/)
      fireEvent.mouseDown(lyricText, { button: 0 })
      expect(mockStartDesktopWindowDrag).toHaveBeenCalled()

      // 鼠标离开贴边胶囊后经延迟与滑出过渡，触发右边缘自动收起
      const root = container.firstElementChild as HTMLElement
      fireEvent.mouseLeave(root)
      act(() => {
        vi.advanceTimersByTime(600)
      })
      expect(mockSetDesktopMiniEdgeHidden).toHaveBeenCalledWith(true)
      expect(useDesktopOfflineStore.getState().miniEdgeHidden).toBe(true)

      // 收起态渲染右侧呼出窄条，鼠标滑过立即呼出完整胶囊
      const peekBtn = screen.getByLabelText('呼出迷你播放器')
      fireEvent.mouseEnter(peekBtn)
      expect(mockSetDesktopMiniEdgeHidden).toHaveBeenCalledWith(false)
      expect(useDesktopOfflineStore.getState().miniEdgeHidden).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })
})
