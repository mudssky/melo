import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'
import {
  clampFloatingPosition,
  clampFloatingSize,
  FloatingLyricsSurface,
  resolveFloatingLyricPair,
  stepFloatingFontSize,
} from './FloatingLyricsSurface'

describe('FloatingLyricsSurface 核心歌词解析与交互', () => {
  it('按时间轴精准提取当前高亮主行与下一句预览行', () => {
    const timed = [
      { timestampSeconds: 0, text: '第一句歌词' },
      { timestampSeconds: 10, text: '第二句歌词' },
      { timestampSeconds: 20, text: '第三句歌词' },
    ]
    const mid = resolveFloatingLyricPair(timed, null, 12.5, '测试歌', '艺人')
    expect(mid).toEqual({
      primary: '第二句歌词',
      secondary: '第三句歌词',
      synced: true,
    })

    const last = resolveFloatingLyricPair(timed, null, 25, '测试歌', '艺人')
    expect(last).toEqual({
      primary: '第三句歌词',
      secondary: null,
      synced: true,
    })
  })

  it('无时间轴时依次优雅降级至纯文本歌词或曲名占位', () => {
    const plain = resolveFloatingLyricPair(
      [],
      '纯文本第一行\n纯文本第二行',
      0,
      '歌名',
      '艺人',
    )
    expect(plain).toEqual({
      primary: '纯文本第一行',
      secondary: '纯文本第二行',
      synced: false,
    })

    const fallback = resolveFloatingLyricPair([], null, 0, '赤伶', 'HITA')
    expect(fallback.primary).toBe('赤伶')
    expect(fallback.secondary).toContain('HITA')
    expect(fallback.synced).toBe(false)
  })

  it('拖拽坐标钳制与字号步进保持在安全边界内', () => {
    expect(
      clampFloatingPosition(
        { x: -100, y: 9999 },
        { width: 500, height: 100 },
        { width: 1280, height: 720 },
      ),
    ).toEqual({ x: 12, y: 608 })

    expect(
      clampFloatingSize(
        { width: 120, height: 400 },
        { width: 1280, height: 720 },
      ),
    ).toEqual({ width: 320, height: 260 })

    expect(stepFloatingFontSize('sm', -1)).toBe('sm')
    expect(stepFloatingFontSize('sm', 1)).toBe('md')
    expect(stepFloatingFontSize('md', 1)).toBe('lg')
    expect(stepFloatingFontSize('lg', 1)).toBe('lg')
  })

  it('独立组件正确渲染歌词并透传播控与关闭事件', () => {
    const onTogglePlay = vi.fn()
    const onClose = vi.fn()
    render(
      <FloatingLyricsSurface
        title="赤伶"
        artist="HITA"
        isPlaying={true}
        lyrics={{
          primary: '戏一折水袖起落',
          secondary: '唱悲欢唱离合',
          synced: true,
        }}
        fontSize="md"
        twoLine={true}
        locked={false}
        onPrev={vi.fn()}
        onTogglePlay={onTogglePlay}
        onNext={vi.fn()}
        onStepFontSize={vi.fn()}
        onToggleTwoLine={vi.fn()}
        onToggleLocked={vi.fn()}
        onClose={onClose}
      />,
    )

    expect(screen.getByText('戏一折水袖起落')).toBeTruthy()
    expect(screen.getByText('唱悲欢唱离合')).toBeTruthy()
    fireEvent.click(screen.getByLabelText('悬浮歌词暂停'))
    expect(onTogglePlay).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByLabelText('关闭悬浮歌词'))
    expect(onClose).toHaveBeenCalledTimes(1)
  })
})
