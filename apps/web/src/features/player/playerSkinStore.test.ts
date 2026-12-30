import { beforeEach, describe, expect, it } from 'vitest'
import {
  buildDefaultSkinConfigs,
  countSkinOverrides,
  DEFAULT_SPECTRUM_HEIGHT,
  DEFAULT_SPECTRUM_INTENSITY,
  DEFAULT_SPECTRUM_OPACITY,
  getPlayerSkinPreset,
  PLAYER_SKINS,
  resolveAdaptiveSpectrumHeight,
  usePlayerSkinStore,
} from './playerSkinStore'

describe('playerSkinStore', () => {
  beforeEach(() => {
    window.localStorage.clear()
    usePlayerSkinStore.setState({
      skinId: 'classic-vinyl',
      skinConfigs: buildDefaultSkinConfigs(),
      globalLyricsMotion: 'glow',
      globalLyricsBlur: 0.6,
      globalSpectrumStyle: 'hills',
      globalSpectrumHeight: DEFAULT_SPECTRUM_HEIGHT,
      globalSpectrumIntensity: DEFAULT_SPECTRUM_INTENSITY,
      globalSpectrumOpacity: DEFAULT_SPECTRUM_OPACITY,
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
      lyricsMotion: 'glow',
      lyricsBlur: 0.6,
      spectrumStyle: 'hills',
      spectrumHeight: DEFAULT_SPECTRUM_HEIGHT,
      spectrumIntensity: DEFAULT_SPECTRUM_INTENSITY,
      spectrumOpacity: DEFAULT_SPECTRUM_OPACITY,
    })
  })

  it('默认启用经典黑胶、浅色柔光与山峦极光波频谱', () => {
    const state = usePlayerSkinStore.getState()
    expect(state.skinId).toBe('classic-vinyl')
    expect(state.bgTone).toBe('light')
    expect(state.followAppTheme).toBe(false)
    expect(state.spectrumStyle).toBe('hills')
    expect(state.globalSpectrumStyle).toBe('hills')
  })

  it('按皮肤正确区分可定制舞台与预设暗色舞台皮肤', () => {
    expect(PLAYER_SKINS.length).toBe(4)
    expect(getPlayerSkinPreset('classic-vinyl').configurable).toBe(true)
    expect(getPlayerSkinPreset('album-aurora').configurable).toBe(true)
    expect(getPlayerSkinPreset('lyric-cinema').configurable).toBe(false)
    expect(getPlayerSkinPreset('retro-tape').configurable).toBe(false)
  })

  it('支持全局默认跨皮肤共享，同时允许单皮肤按需覆写并恢复跟随全局', () => {
    const store = usePlayerSkinStore.getState()

    // 修改全局默认：所有未覆写的皮肤同步生效
    store.setLyricsMotion('bounce')
    store.setLyricsBlur(9.5)
    store.setSpectrumStyle('wave')

    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')
    expect(usePlayerSkinStore.getState().lyricsBlur).toBe(4)
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')

    // 切到复古磁带，单独覆写它的频谱为 bars、歌词动效为 simple
    store.setSkinId('retro-tape')
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
    store.updateSkinAppearance('retro-tape', {
      spectrumStyle: 'bars',
      lyricsMotion: 'simple',
    })
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('bars')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('simple')
    expect(usePlayerSkinStore.getState().globalSpectrumStyle).toBe('wave')
    expect(
      countSkinOverrides(
        usePlayerSkinStore.getState().skinConfigs['retro-tape'],
      ),
    ).toBe(2)

    // 切回经典黑胶：依然自动走全局默认（wave / bounce）
    store.setSkinId('classic-vinyl')
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')

    // 切回复古磁带并清除频谱覆写：恢复跟随全局 wave，但歌词仍保留专属 simple
    store.setSkinId('retro-tape')
    store.updateSkinAppearance('retro-tape', { spectrumStyle: null })
    expect(usePlayerSkinStore.getState().spectrumStyle).toBe('wave')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('simple')

    // 一键重置复古磁带：清空全部覆写，全部回归全局
    store.resetSkinConfig('retro-tape')
    expect(usePlayerSkinStore.getState().lyricsMotion).toBe('bounce')
    expect(
      countSkinOverrides(
        usePlayerSkinStore.getState().skinConfigs['retro-tape'],
      ),
    ).toBe(0)

    const raw = window.localStorage.getItem('melo.v2.playerSkin')
    expect(raw).not.toBeNull()
    const parsed = JSON.parse(raw ?? '{}') as Record<string, unknown>
    expect(parsed.globalSpectrumStyle).toBe('wave')
    expect(parsed.globalLyricsBlur).toBe(4)

    store.setLyricsBlur(-2)
    expect(usePlayerSkinStore.getState().lyricsBlur).toBe(0)
  })

  it('支持频谱高度自适应档、固定像素边界钳位、单皮肤覆写与一键重置', () => {
    const store = usePlayerSkinStore.getState()
    expect(store.spectrumHeight).toBe('auto')
    expect(store.spectrumIntensity).toBe(1.0)
    expect(store.spectrumOpacity).toBe(0.7)

    // 校验视口自适应高度曲线（720p / 1080p / 4K / 极矮窗）
    expect(resolveAdaptiveSpectrumHeight(400)).toBe(88)
    expect(resolveAdaptiveSpectrumHeight(720)).toBe(115)
    expect(resolveAdaptiveSpectrumHeight(1080)).toBe(173)
    expect(resolveAdaptiveSpectrumHeight(1600)).toBe(188)

    // 全局调节并验证边界钳位
    store.setSpectrumHeight(360)
    store.setSpectrumIntensity(2.5)
    store.setSpectrumOpacity(0.05)
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe(280)
    expect(usePlayerSkinStore.getState().spectrumIntensity).toBe(1.6)
    expect(usePlayerSkinStore.getState().spectrumOpacity).toBe(0.2)

    // 切到流动歌词皮肤，单独覆写为自适应档和透明度，幅度继续跟随全局
    store.setSkinId('lyric-cinema')
    store.updateSkinAppearance('lyric-cinema', {
      spectrumHeight: 'auto',
      spectrumOpacity: 0.85,
    })
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe('auto')
    expect(usePlayerSkinStore.getState().spectrumIntensity).toBe(1.6)
    expect(usePlayerSkinStore.getState().spectrumOpacity).toBe(0.85)
    expect(
      countSkinOverrides(
        usePlayerSkinStore.getState().skinConfigs['lyric-cinema'],
      ),
    ).toBe(2)

    // 切回经典黑胶：依然走全局值 280；执行恢复全局默认后回到 'auto'
    store.setSkinId('classic-vinyl')
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe(280)
    store.resetGlobalSpectrumTuning()
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe('auto')
    expect(usePlayerSkinStore.getState().spectrumIntensity).toBe(1.0)
    expect(usePlayerSkinStore.getState().spectrumOpacity).toBe(0.7)

    // 流动歌词改为固定像素 180px，单项清除后回归全局 'auto'
    store.setSkinId('lyric-cinema')
    store.updateSkinAppearance('lyric-cinema', { spectrumHeight: 180 })
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe(180)
    store.updateSkinAppearance('lyric-cinema', { spectrumHeight: null })
    expect(usePlayerSkinStore.getState().spectrumHeight).toBe('auto')
  })
})
