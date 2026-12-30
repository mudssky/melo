import { fireEvent, render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as apiClient from '../../api/client'
import { PlayerSkinDrawer } from './PlayerSkinDrawer'
import {
  buildDefaultPlayerSkinState,
  usePlayerSkinStore,
} from './playerSkinStore'

describe('PlayerSkinDrawer', () => {
  beforeEach(() => {
    vi.restoreAllMocks()
    vi.spyOn(apiClient, 'listCustomFonts').mockResolvedValue({
      fonts: [],
      catalog: [],
    })
    window.localStorage.clear()
    usePlayerSkinStore.setState(buildDefaultPlayerSkinState())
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

  it('supports global and per-skin spectrum height/intensity/opacity tuning and hides controls when spectrum is none', () => {
    render(<PlayerSkinDrawer open onClose={vi.fn()} />)

    // 全局表现页调节高度/幅度/透明度
    fireEvent.click(screen.getByRole('tab', { name: '全局表现' }))
    const globalHeight = screen.getByLabelText('全局频谱高度')
    const globalIntensity = screen.getByLabelText('全局频谱跳动幅度')
    const globalOpacity = screen.getByLabelText('全局频谱透明度')
    fireEvent.change(globalHeight, { target: { value: '96' } })
    fireEvent.change(globalIntensity, { target: { value: '1.1' } })
    fireEvent.change(globalOpacity, { target: { value: '0.85' } })
    expect(usePlayerSkinStore.getState().globalSpectrumHeight).toBe(96)
    expect(usePlayerSkinStore.getState().globalSpectrumIntensity).toBe(1.1)
    expect(usePlayerSkinStore.getState().globalSpectrumOpacity).toBe(0.85)

    // 关闭全局频谱时隐藏微调滑块
    fireEvent.click(screen.getByText('无频谱'))
    expect(screen.queryByLabelText('全局频谱高度')).toBeNull()

    // 重新打开频谱并在单皮肤页单独覆写高度，再点击「自适应」切回自动档
    fireEvent.click(screen.getByText('山峦极光波'))
    fireEvent.click(screen.getByRole('button', { name: '自适应' }))
    expect(usePlayerSkinStore.getState().globalSpectrumHeight).toBe('auto')

    fireEvent.click(screen.getByRole('tab', { name: '皮肤' }))
    fireEvent.click(screen.getByRole('button', { name: '定制 经典黑胶' }))
    const skinHeight = screen.getByLabelText('经典黑胶 频谱高度')
    fireEvent.change(skinHeight, { target: { value: '140' } })
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe(140)
    expect(usePlayerSkinStore.getState().globalSpectrumHeight).toBe('auto')
  })

  it('supports global and per-skin lyrics font, weight, and font size customization', () => {
    render(<PlayerSkinDrawer open onClose={vi.fn()} />)

    // 在「全局表现」中切换系统预设字体、字重与基准字号
    fireEvent.click(screen.getByRole('tab', { name: '全局表现' }))
    fireEvent.click(screen.getByRole('button', { name: '霞鹜文楷' }))
    fireEvent.click(screen.getByRole('button', { name: '醒目' }))
    fireEvent.change(screen.getByLabelText('全局歌词基准字号'), {
      target: { value: '20' },
    })

    expect(usePlayerSkinStore.getState().globalLyricsFont.family).toBe(
      'LXGW WenKai',
    )
    expect(usePlayerSkinStore.getState().lyricsFontFamily).toBe('LXGW WenKai')
    expect(usePlayerSkinStore.getState().lyricsFontWeight).toBe(600)
    expect(usePlayerSkinStore.getState().lyricsFontSize).toBe(20)

    // 切到「复古磁带」单皮肤定制，独立覆写手动字体与轻盈字重
    fireEvent.click(screen.getByRole('tab', { name: '皮肤' }))
    fireEvent.click(screen.getByRole('button', { name: '定制 复古磁带' }))
    const manualInput = screen.getByLabelText('复古磁带 手动输入歌词字体名')
    fireEvent.change(manualInput, { target: { value: 'Source Han Serif SC' } })
    fireEvent.click(screen.getByRole('button', { name: '应用' }))
    fireEvent.click(screen.getByRole('button', { name: '轻盈' }))

    expect(usePlayerSkinStore.getState().lyricsFontFamily).toBe(
      'Source Han Serif SC',
    )
    expect(usePlayerSkinStore.getState().lyricsFontWeight).toBe(400)
    expect(usePlayerSkinStore.getState().globalLyricsFont.family).toBe(
      'LXGW WenKai',
    )
    expect(usePlayerSkinStore.getState().globalLyricsFontWeight).toBe(600)

    // 返回皮肤画廊可见「专属 · 2」角标
    fireEvent.click(screen.getByRole('button', { name: '返回皮肤画廊' }))
    expect(screen.getByText('专属 · 2')).toBeTruthy()
  })
})
