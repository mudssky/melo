import { act, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type {
  DesktopLyricsStateEvent,
  DesktopLyricsSyncEvent,
} from '../../desktop/bridge'
import { parseRichLyrics } from '../../lib/lyrics'
import { DesktopLyricsWindow } from './DesktopLyricsWindow'
import {
  buildDesktopLyricsSyncPayload,
  buildRichLineFromDesktopPayload,
  computeInterpolatedLyricTime,
  toggleLyricsOverlayForEnv,
} from './desktopLyricsControl'

const bridgeMocks = vi.hoisted(() => {
  let syncHandler: ((payload: DesktopLyricsSyncEvent) => void) | null = null
  let stateHandler: ((state: DesktopLyricsStateEvent) => void) | null = null
  let lockHandler: ((locked: boolean) => void) | null = null

  return {
    getDesktopWindowState: vi.fn(async () => ({
      mini_mode: false,
      mini_playlist_expanded: false,
      desktop_lyrics_open: true,
      desktop_lyrics_locked: false,
    })),
    setDesktopLyricsOpen: vi.fn(async () => null),
    setDesktopLyricsLocked: vi.fn(async () => null),
    startDesktopWindowDrag: vi.fn(async () => {}),
    emitDesktopMediaAction: vi.fn(async () => {}),
    subscribeDesktopLyricsSync: vi.fn(
      async (handler: (payload: DesktopLyricsSyncEvent) => void) => {
        syncHandler = handler
        return () => {
          syncHandler = null
        }
      },
    ),
    subscribeDesktopLyricsState: vi.fn(
      async (handler: (state: DesktopLyricsStateEvent) => void) => {
        stateHandler = handler
        return () => {
          stateHandler = null
        }
      },
    ),
    subscribeDesktopLyricsLock: vi.fn(
      async (handler: (locked: boolean) => void) => {
        lockHandler = handler
        return () => {
          lockHandler = null
        }
      },
    ),
    emitSync: (payload: DesktopLyricsSyncEvent) => syncHandler?.(payload),
    emitState: (state: DesktopLyricsStateEvent) => stateHandler?.(state),
    emitLock: (locked: boolean) => lockHandler?.(locked),
    resetHandlers: () => {
      syncHandler = null
      stateHandler = null
      lockHandler = null
    },
  }
})

vi.mock('../../desktop/bridge', () => ({
  attachDesktopDragRegion: () => () => {},
  getDesktopWindowState: bridgeMocks.getDesktopWindowState,
  setDesktopLyricsOpen: bridgeMocks.setDesktopLyricsOpen,
  setDesktopLyricsLocked: bridgeMocks.setDesktopLyricsLocked,
  emitDesktopMediaAction: bridgeMocks.emitDesktopMediaAction,
  subscribeDesktopLyricsSync: bridgeMocks.subscribeDesktopLyricsSync,
  subscribeDesktopLyricsState: bridgeMocks.subscribeDesktopLyricsState,
  subscribeDesktopLyricsLock: bridgeMocks.subscribeDesktopLyricsLock,
}))

describe('desktopLyricsControl 路由与逐字时钟插值', () => {
  it('桌面端切换仅控制独立原生窗且绝不触碰 Web 浮层；Web 端保持原行为', async () => {
    const setWebFloatingOpen = vi.fn()
    const setDesktopLyricsState = vi.fn()
    const invokeDesktopLyricsOpen = vi.fn(async (open: boolean) => ({
      mini_mode: false,
      mini_playlist_expanded: false,
      desktop_lyrics_open: open,
      desktop_lyrics_locked: false,
    }))

    // Tauri 桌面端开启独立窗口
    const desktopOpened = await toggleLyricsOverlayForEnv({
      desktop: true,
      webFloatingOpen: false,
      desktopLyricsOpen: false,
      setWebFloatingOpen,
      setDesktopLyricsState,
      invokeDesktopLyricsOpen,
    })
    expect(desktopOpened).toBe(true)
    expect(invokeDesktopLyricsOpen).toHaveBeenCalledWith(true)
    expect(setDesktopLyricsState).toHaveBeenCalledWith(true, false)
    expect(setWebFloatingOpen).not.toHaveBeenCalled()

    // Web 浏览器端走页内悬浮歌词
    invokeDesktopLyricsOpen.mockClear()
    setDesktopLyricsState.mockClear()
    const webOpened = await toggleLyricsOverlayForEnv({
      desktop: false,
      webFloatingOpen: false,
      desktopLyricsOpen: false,
      setWebFloatingOpen,
      setDesktopLyricsState,
      invokeDesktopLyricsOpen,
    })
    expect(webOpened).toBe(true)
    expect(setWebFloatingOpen).toHaveBeenCalledWith(true)
    expect(invokeDesktopLyricsOpen).not.toHaveBeenCalled()
    expect(setDesktopLyricsState).not.toHaveBeenCalled()
  })

  it('构建富歌词快照保留逐字时间轴与双语译文，并支持逆向还原 RichLyricLine', () => {
    const rawLrc = [
      '[00:10.00]Hello world',
      '[00:10.00]你好世界',
      '[00:15.00]Second line',
    ].join('\n')
    const richLines = parseRichLyrics(rawLrc, null, 200)

    const payload = buildDesktopLyricsSyncPayload({
      richLines,
      plainLyrics: rawLrc,
      positionSeconds: 11.2,
      isPlaying: true,
      track: { title: 'Test Song', artist: 'Tester' },
      font: { family: 'LXGW WenKai', id: 7, weight: 600 },
    })

    expect(payload.synced).toBe(true)
    expect(payload.primary_line).toBe('Hello world')
    expect(payload.translated_line).toBe('你好世界')
    expect(payload.secondary_line).toBe('Second line')
    expect(payload.position_seconds).toBeCloseTo(11.2, 3)
    expect(payload.line_start_seconds).toBeCloseTo(10, 3)
    expect(payload.words.length).toBeGreaterThan(0)
    expect(payload.lyrics_font_family).toBe('LXGW WenKai')
    expect(payload.lyrics_font_id).toBe(7)
    expect(payload.lyrics_font_weight).toBe(600)

    const reconstructed = buildRichLineFromDesktopPayload(payload)
    expect(reconstructed).not.toBeNull()
    expect(reconstructed?.text).toBe('Hello world')
    expect(reconstructed?.translatedText).toBe('你好世界')
    expect(reconstructed?.words.length).toBe(payload.words.length)

    // 无同步歌词时优雅降级
    const fallback = buildDesktopLyricsSyncPayload({
      richLines: [],
      plainLyrics: '纯文本第一行\n纯文本第二行',
      positionSeconds: 3,
      isPlaying: false,
      track: { title: 'Fallback', artist: null },
      font: { family: null, id: null, weight: 500 },
    })
    expect(fallback.synced).toBe(false)
    expect(fallback.words).toEqual([])
    expect(fallback.primary_line).toBe('纯文本第一行')
    expect(fallback.secondary_line).toBe('纯文本第二行')
  })

  it('本地 60fps 时钟插值在播放态平滑推进并在暂停态保持锚点不动', () => {
    expect(
      computeInterpolatedLyricTime({
        anchorPositionSeconds: 12.5,
        anchorTimestampMs: 1000,
        nowTimestampMs: 1500,
        isPlaying: false,
        lineEndSeconds: 16,
      }),
    ).toBeCloseTo(12.5, 4)

    expect(
      computeInterpolatedLyricTime({
        anchorPositionSeconds: 12.5,
        anchorTimestampMs: 1000,
        nowTimestampMs: 1750,
        isPlaying: true,
        lineEndSeconds: 16,
      }),
    ).toBeCloseTo(13.25, 4)

    // 超出当前行尾 + 1.5s 后温和封顶，防止断连无限漂移
    expect(
      computeInterpolatedLyricTime({
        anchorPositionSeconds: 12.5,
        anchorTimestampMs: 1000,
        nowTimestampMs: 25_000,
        isPlaying: true,
        lineEndSeconds: 16,
      }),
    ).toBeCloseTo(17.5, 4)
  })
})

describe('DesktopLyricsWindow 独立桌面歌词窗渲染与锁定交互', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    window.localStorage.clear()
    bridgeMocks.resetHandlers()
    vi.clearAllMocks()
  })

  afterEach(() => {
    vi.useRealTimers()
  })

  it('接收逐字同步歌词与双语译文时正确渲染，并持久化字号与单双行偏好', async () => {
    const { unmount } = render(<DesktopLyricsWindow />)
    await act(async () => {
      await Promise.resolve()
    })

    act(() => {
      bridgeMocks.emitSync({
        title: '晴天',
        artist: '周杰伦',
        primary_line: '故事的小黄花',
        secondary_line: '从出生那年就飘着',
        synced: true,
        is_playing: true,
        lyrics_font_family: null,
        lyrics_font_id: null,
        lyrics_font_weight: 500,
        position_seconds: 10.5,
        line_start_seconds: 10,
        line_end_seconds: 13,
        translated_line: 'Little yellow flower of the story',
        words: [
          { start_seconds: 10, end_seconds: 10.8, text: '故事' },
          { start_seconds: 10.8, end_seconds: 11.6, text: '的' },
          { start_seconds: 11.6, end_seconds: 13, text: '小黄花' },
        ],
      })
    })

    expect(screen.getByText('故事')).toBeTruthy()
    expect(screen.getByText('小黄花')).toBeTruthy()
    expect(screen.getByText('Little yellow flower of the story')).toBeTruthy()
    expect(screen.getByText('从出生那年就飘着')).toBeTruthy()

    // 切换为单行并增大字号 -> 写入 localStorage
    fireEvent.click(screen.getByLabelText('切换单行歌词'))
    fireEvent.click(screen.getByLabelText('增大悬浮歌词字号'))
    expect(screen.queryByText('从出生那年就飘着')).toBeNull()

    const savedRaw = window.localStorage.getItem('melo.v2.desktopLyrics.pref')
    expect(savedRaw).not.toBeNull()
    expect(JSON.parse(savedRaw as string)).toEqual({
      twoLine: false,
      fontSize: 'lg',
    })

    // 重新挂载应还原持久化偏好
    unmount()
    render(<DesktopLyricsWindow />)
    await act(async () => {
      await Promise.resolve()
    })
    expect(screen.getByLabelText('切换双行歌词')).toBeTruthy()
    expect(
      (screen.getByLabelText('增大悬浮歌词字号') as HTMLButtonElement).disabled,
    ).toBe(true)
  })

  it('进入穿透锁定时隐藏工具条并展示短暂解锁指引，解锁后恢复交互控件', async () => {
    render(<DesktopLyricsWindow />)
    await act(async () => {
      await Promise.resolve()
    })

    // 初始未锁定，工具条可见
    expect(screen.getByLabelText('锁定悬浮歌词')).toBeTruthy()

    // 点击锁定穿透
    fireEvent.click(screen.getByLabelText('锁定悬浮歌词'))
    expect(bridgeMocks.setDesktopLyricsLocked).toHaveBeenCalledWith(true)

    // 工具条已隐藏，显示短暂穿透提示
    expect(screen.queryByLabelText('锁定悬浮歌词')).toBeNull()
    expect(
      screen.getByText('已锁定穿透 · 可从主窗口或托盘菜单解锁'),
    ).toBeTruthy()

    // 超时后提示自动淡出隐藏
    act(() => {
      vi.advanceTimersByTime(3000)
    })
    expect(
      screen.queryByText('已锁定穿透 · 可从主窗口或托盘菜单解锁'),
    ).toBeNull()

    // 主窗或托盘广播解锁事件后恢复工具条
    act(() => {
      bridgeMocks.emitState({ open: true, locked: false })
    })
    expect(screen.getByLabelText('锁定悬浮歌词')).toBeTruthy()
  })
})
