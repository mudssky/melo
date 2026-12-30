import { beforeEach, describe, expect, it } from 'vitest'
import { SKIN_PRESETS, useSkinStore } from './skinStore'

describe('skinStore 换肤中心状态机', () => {
  beforeEach(() => {
    window.localStorage.clear()
    document.documentElement.removeAttribute('data-skin')
    document.documentElement.removeAttribute('data-motion')
    document.documentElement.style.removeProperty('--accent-primary')
    document.documentElement.style.removeProperty('--ui-font-scale')
    document.documentElement.style.removeProperty('--font-sans')
    useSkinStore.setState({
      skinId: 'studio-paper',
      customAccent: null,
      vinylCover: false,
      fontScale: 100,
      fontPreset: 'default',
      motionMode: 'system',
    })
  })

  it('内置 5 套皮肤预设且默认浅色 studio-paper', () => {
    expect(SKIN_PRESETS).toHaveLength(5)
    expect(useSkinStore.getState().skinId).toBe('studio-paper')
  })

  it('切换皮肤会写入 data-skin 与 localStorage，并重置旧自定义强调色', () => {
    useSkinStore.getState().setCustomAccent('#d9485f')
    expect(
      document.documentElement.style.getPropertyValue('--accent-primary'),
    ).toBe('#d9485f')

    useSkinStore.getState().setSkin('matcha-mist')
    expect(document.documentElement.getAttribute('data-skin')).toBe(
      'matcha-mist',
    )
    expect(useSkinStore.getState().customAccent).toBeNull()

    useSkinStore.getState().hydrate()
    expect(useSkinStore.getState().skinId).toBe('matcha-mist')
  })

  it('切回默认 studio-paper 时移除 data-skin 属性', () => {
    useSkinStore.getState().setSkin('studio-obsidian')
    expect(document.documentElement.getAttribute('data-skin')).toBe(
      'studio-obsidian',
    )
    useSkinStore.getState().setSkin('studio-paper')
    expect(document.documentElement.hasAttribute('data-skin')).toBe(false)
  })

  it('支持调整界面字号缩放与中文字体风格并持久化', () => {
    useSkinStore.getState().setFontScale(120)
    useSkinStore.getState().setFontPreset('wenkai')
    expect(
      document.documentElement.style.getPropertyValue('--ui-font-scale'),
    ).toBe('1.2')
    expect(
      document.documentElement.style.getPropertyValue('--font-sans'),
    ).toContain('LXGW WenKai')

    useSkinStore.setState({ fontScale: 100, fontPreset: 'default' })
    useSkinStore.getState().hydrate()
    expect(useSkinStore.getState().fontScale).toBe(120)
    expect(useSkinStore.getState().fontPreset).toBe('wenkai')
  })

  it('支持切换全局动效模式（跟随系统 / 标准 / 减弱）并同步 data-motion 与持久化', () => {
    expect(useSkinStore.getState().motionMode).toBe('system')
    expect(document.documentElement.hasAttribute('data-motion')).toBe(false)

    useSkinStore.getState().setMotionMode('reduced')
    expect(document.documentElement.getAttribute('data-motion')).toBe('reduced')

    useSkinStore.setState({ motionMode: 'system' })
    useSkinStore.getState().hydrate()
    expect(useSkinStore.getState().motionMode).toBe('reduced')
    expect(document.documentElement.getAttribute('data-motion')).toBe('reduced')

    useSkinStore.getState().setMotionMode('full')
    expect(document.documentElement.getAttribute('data-motion')).toBe('full')

    useSkinStore.getState().setMotionMode('system')
    expect(document.documentElement.hasAttribute('data-motion')).toBe(false)
  })
})
