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
      globalLyricsMotion: 'glow',
      globalLyricsBlur: 0.6,
      globalSpectrumStyle: 'hills',
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
      lyricsMotion: 'glow',
      lyricsBlur: 0.6,
      spectrumStyle: 'hills',
    })
  })

  it('uses top dual tabs for skin gallery vs global appearance and supports per-skin overrides', () => {
    render(<PlayerSkinDrawer open onClose={vi.fn()} />)

    // 顶栏双 Tab 分离：默认展示纯净皮肤画廊，全部 4 套皮肤均有铅笔编辑入口
    expect(screen.getByRole('tab', { name: '皮肤' })).toBeTruthy()
    expect(screen.getByRole('tab', { name: '全局表现' })).toBeTruthy()
    expect(screen.queryByText('背景颜色')).toBeNull()
    expect(screen.getByRole('button', { name: '定制 经典黑胶' })).toBeTruthy()
    expect(screen.getByRole('button', { name: '定制 复古磁带' })).toBeTruthy()

    // 切到顶部「全局表现」Tab 修改跨皮肤默认值
    fireEvent.click(screen.getByRole('tab', { name: '全局表现' }))
    fireEvent.click(screen.getByText('逐字微弹'))
    fireEvent.click(screen.getByText('双轨丝带波'))
    expect(usePlayerSkinStore.getState().globalLyricsMotion).toBe('bounce')
    expect(usePlayerSkinStore.getState().globalSpectrumStyle).toBe('wave')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')

    // 切回「皮肤」Tab，点「复古磁带」小铅笔单独覆写其频谱为律动双层柱
    fireEvent.click(screen.getByRole('tab', { name: '皮肤' }))
    fireEvent.click(screen.getByRole('button', { name: '定制 复古磁带' }))
    expect(screen.getByText('定制 · 复古磁带')).toBeTruthy()
    fireEvent.click(screen.getByText('律动双层柱'))
    expect(usePlayerSkinStore.getState().skinId).toBe('retro-tape')
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('bars')
    expect(usePlayerSkinStore.getState().globalSpectrumStyle).toBe('wave')

    // 返回画廊可见「专属 · 1」角标，切回经典黑胶继续继承全局 wave
    fireEvent.click(screen.getByRole('button', { name: '返回皮肤画廊' }))
    expect(screen.getByText('专属 · 1')).toBeTruthy()
    fireEvent.click(screen.getByText('经典黑胶'))
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
  })
})
