import { beforeEach, describe, expect, it } from 'vitest'
import {
  buildDefaultSkinConfigs,
  getPlayerSkinPreset,
  PLAYER_SKINS,
  usePlayerSkinStore,
} from './playerSkinStore'

describe('playerSkinStore', () => {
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

  it('默认启用经典黑胶、浅色柔光与山峦极光波频谱', () => {
    const state = usePlayerSkinStore.getState()
    expect(state.skinId).toBe('classic-vinyl')
    expect(state.bgTone).toBe('light')
    expect(state.followAppTheme).toBe(false)
    expect(state.spectrumStyle).toBe('hills')
  })

  it('按皮肤正确区分可定制皮肤与预设舞台皮肤', () => {
    expect(PLAYER_SKINS.length).toBe(4)
    expect(getPlayerSkinPreset('classic-vinyl').configurable).toBe(true)
    expect(getPlayerSkinPreset('album-aurora').configurable).toBe(true)
    expect(getPlayerSkinPreset('lyric-cinema').configurable).toBe(false)
    expect(getPlayerSkinPreset('retro-tape').configurable).toBe(false)
  })

  it('单皮肤外观按皮肤独立记忆，通用歌词与频谱跨皮肤共享', () => {
    const store = usePlayerSkinStore.getState()
    store.updateSkinAppearance('classic-vinyl', {
      bgTone: 'light',
      lyricsAlign: 'left',
    })
    store.setSkinId('album-aurora')
    store.setBgTone('dark')
    store.setLyricsAlign('center')
    store.setLyricsMotion('bounce')
    store.setLyricsBlur(9.5)
    store.setSpectrumStyle('wave')

    // 切回经典黑胶：背景与版式各自独立记忆，但歌词动效、模糊度与频谱保持全局共享
    store.setSkinId('classic-vinyl')
    const back = usePlayerSkinStore.getState()
    expect(back.bgTone).toBe('light')
    expect(back.lyricsAlign).toBe('left')
    expect(back.lyricsMotion).toBe('bounce')
    expect(back.lyricsBlur).toBe(4)
    expect(back.spectrumStyle).toBe('wave')

    // 切到复古磁带仍保持全局歌词与频谱设置
    store.setSkinId('retro-tape')
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')

    // 重置单皮肤只恢复该皮肤默认外观
    store.resetSkinConfig('album-aurora')
    store.setSkinId('album-aurora')
    expect(usePlayerSkinStore.getState().bgTone).toBe('light')
    expect(usePlayerSkinStore.getState().lyricsAlign).toBe('left')

    const raw = window.localStorage.getItem('melo.v2.playerSkin')
    expect(raw).not.toBeNull()
    const parsed = JSON.parse(raw ?? '{}') as Record<string, unknown>
    expect(parsed.spectrumStyle).toBe('wave')
    expect(parsed.lyricsBlur).toBe(4)

    store.setLyricsBlur(-2)
    expect(usePlayerSkinStore.getState().lyricsBlur).toBe(0)
  })
})
