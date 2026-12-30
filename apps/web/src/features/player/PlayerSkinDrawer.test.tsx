import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { PlayerSkinDrawer } from './PlayerSkinDrawer'
import { buildDefaultSkinConfigs, usePlayerSkinStore } from './playerSkinStore'

describe('PlayerSkinDrawer', () => {
  beforeEach(() => {
    window.localStorage.clear()
    usePlayerSkinStore.setState({
      skinId: 'classic-vinyl',
      skinConfigs: buildDefaultSkinConfigs(),
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
      lyricsMotion: 'glow',
      lyricsBlur: 0.6,
      spectrumStyle: 'hills',
    })
  })

  it('keeps gallery clean and navigates into per-skin & global sub-views', () => {
    render(<PlayerSkinDrawer open onClose={vi.fn()} />)

    // 一级画廊不直接堆叠表单项
    expect(screen.getByText('选择皮肤')).toBeTruthy()
    expect(screen.queryByText('背景颜色')).toBeNull()
    expect(screen.queryByText('歌词动效')).toBeNull()

    // 仅可定制皮肤带小铅笔定制按钮
    expect(screen.getByRole('button', { name: '定制 经典黑胶' })).toBeTruthy()
    expect(screen.getByRole('button', { name: '定制 流光方封' })).toBeTruthy()
    expect(screen.queryByRole('button', { name: '定制 流动歌词' })).toBeNull()

    // 点击小铅笔进入流光方封二级定制页并独立保存深色沉浸
    fireEvent.click(screen.getByRole('button', { name: '定制 流光方封' }))
    expect(screen.getByText('定制 · 流光方封')).toBeTruthy()
    fireEvent.click(screen.getByText('深色沉浸'))
    expect(usePlayerSkinStore.getState().skinId).toBe('album-aurora')
    expect(usePlayerSkinStore.getState().bgTone).toBe('dark')

    // 返回一级画廊并进入全局歌词表现二级页
    fireEvent.click(screen.getByRole('button', { name: '返回皮肤画廊' }))
    fireEvent.click(screen.getByText('歌词表现'))
    expect(screen.getByText('通用歌词表现')).toBeTruthy()
    fireEvent.click(screen.getByText('逐字微弹'))
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')

    // 返回并进入全局音频频谱二级页
    fireEvent.click(screen.getByRole('button', { name: '返回皮肤画廊' }))
    fireEvent.click(screen.getByText('音频频谱'))
    fireEvent.click(screen.getByText('双轨丝带波'))
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
  })
})
