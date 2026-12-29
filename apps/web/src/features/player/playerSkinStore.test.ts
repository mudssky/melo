import { beforeEach, describe, expect, it } from 'vitest'
import {
  getPlayerSkinPreset,
  PLAYER_SKINS,
  usePlayerSkinStore,
} from './playerSkinStore'

describe('playerSkinStore', () => {
  beforeEach(() => {
    window.localStorage.clear()
    usePlayerSkinStore.setState({
      skinId: 'classic-vinyl',
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
      lyricsMotion: 'glow',
      lyricsBlur: 0.6,
      spectrumStyle: 'hills',
    })
  })

  it('默认启用经典黑胶、浅色柔光与山峦极光波频谱', () => {
    const state = usePlayerSkinStore.getState()
    expect(state.skinId).toBe('classic-vinyl')
    expect(state.bgTone).toBe('light')
    expect(state.followAppTheme).toBe(false)
    expect(state.spectrumStyle).toBe('hills')
  })

  it('按皮肤正确区分可定制皮肤与开箱即用动效皮肤', () => {
    expect(PLAYER_SKINS.length).toBe(4)
    expect(getPlayerSkinPreset('classic-vinyl').configurable).toBe(true)
    expect(getPlayerSkinPreset('album-aurora').configurable).toBe(true)
    expect(getPlayerSkinPreset('lyric-cinema').configurable).toBe(false)
    expect(getPlayerSkinPreset('retro-tape').configurable).toBe(false)
  })

  it('修改配置会持久化到 localStorage 并夹紧模糊度范围', () => {
    const store = usePlayerSkinStore.getState()
    store.setSkinId('album-aurora')
    store.setBgTone('dark')
    store.setLyricsAlign('center')
    store.setLyricsMotion('simple')
    store.setLyricsBlur(9.5)
    store.setSpectrumStyle('wave')

    const next = usePlayerSkinStore.getState()
    expect(next.skinId).toBe('album-aurora')
    expect(next.bgTone).toBe('dark')
    expect(next.lyricsAlign).toBe('center')
    expect(next.lyricsMotion).toBe('simple')
    expect(next.lyricsBlur).toBe(4)
    expect(next.spectrumStyle).toBe('wave')

    const raw = window.localStorage.getItem('melo.v2.playerSkin')
    expect(raw).not.toBeNull()
    const parsed = JSON.parse(raw ?? '{}') as Record<string, unknown>
    expect(parsed.skinId).toBe('album-aurora')
    expect(parsed.spectrumStyle).toBe('wave')
    expect(parsed.lyricsBlur).toBe(4)

    store.setLyricsBlur(-2)
    expect(usePlayerSkinStore.getState().lyricsBlur).toBe(0)
  })
})
