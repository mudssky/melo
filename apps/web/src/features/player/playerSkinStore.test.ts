import { beforeEach, describe, expect, it, vi } from 'vitest'
import * as apiClient from '../../api/client'
import {
  buildDefaultPlayerSkinState,
  countSkinOverrides,
  DEFAULT_LYRICS_FONT_SIZE,
  DEFAULT_LYRICS_FONT_WEIGHT,
  getPlayerSkinPreset,
  PLAYER_SKINS,
  resolveAdaptiveSpectrumHeight,
  usePlayerSkinStore,
} from './playerSkinStore'

describe('playerSkinStore', () => {
  beforeEach(() => {
    vi.restoreAllMocks()
    window.localStorage.clear()
    usePlayerSkinStore.setState(buildDefaultPlayerSkinState())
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

  it('支持歌词字体、字重与基准字号的全局设置、单皮肤覆写、自定义字体引用清理与跨端同步', async () => {
    const store = usePlayerSkinStore.getState()
    expect(store.lyricsFontFamily).toBeNull()
    expect(store.lyricsFontWeight).toBe(DEFAULT_LYRICS_FONT_WEIGHT)
    expect(store.lyricsFontSize).toBe(DEFAULT_LYRICS_FONT_SIZE)

    // 全局设置自定义字体、字重与越界字号钳位
    store.setLyricsFont({
      family: 'MeloCustomFont-111',
      label: '霞鹜文楷',
      customFontId: 42,
    })
    store.setLyricsFontWeight(600)
    store.setLyricsFontSize(99)

    expect(usePlayerSkinStore.getState().lyricsFontFamily).toBe(
      'MeloCustomFont-111',
    )
    expect(usePlayerSkinStore.getState().lyricsFontId).toBe(42)
    expect(usePlayerSkinStore.getState().lyricsFontWeight).toBe(600)
    expect(usePlayerSkinStore.getState().lyricsFontSize).toBe(24)

    // 单皮肤覆写字体、字重与字号
    store.setSkinId('retro-tape')
    store.updateSkinAppearance('retro-tape', {
      lyricsFontOverride: {
        family: 'Songti SC',
        label: '宋体',
        customFontId: null,
      },
      lyricsFontWeight: 400,
      lyricsFontSize: 15,
    })
    expect(usePlayerSkinStore.getState().lyricsFontFamily).toBe('Songti SC')
    expect(usePlayerSkinStore.getState().lyricsFontId).toBeNull()
    expect(usePlayerSkinStore.getState().lyricsFontWeight).toBe(400)
    expect(usePlayerSkinStore.getState().lyricsFontSize).toBe(15)
    expect(
      countSkinOverrides(
        usePlayerSkinStore.getState().skinConfigs['retro-tape'],
      ),
    ).toBe(3)

    // 切回经典黑胶继续继承全局自定义字体；删除字体 42 后自动清理全局失效引用
    store.setSkinId('classic-vinyl')
    expect(usePlayerSkinStore.getState().lyricsFontId).toBe(42)
    store.clearCustomFontReference(42)
    expect(usePlayerSkinStore.getState().lyricsFontId).toBeNull()
    expect(usePlayerSkinStore.getState().lyricsFontFamily).toBeNull()

    // 服务端跨端同步拉取远端配置并覆盖当前状态
    vi.spyOn(apiClient, 'fetchUserPreference').mockResolvedValue({
      skinId: 'lyric-cinema',
      globalLyricsFont: {
        family: 'LXGW WenKai',
        label: '霞鹜文楷',
        customFontId: null,
      },
      globalLyricsFontWeight: 400,
      globalLyricsFontSize: 20,
    })
    await usePlayerSkinStore.getState().syncFromServer()
    const synced = usePlayerSkinStore.getState()
    expect(synced.skinId).toBe('lyric-cinema')
    expect(synced.lyricsFontFamily).toBe('LXGW WenKai')
    expect(synced.lyricsFontWeight).toBe(400)
    expect(synced.lyricsFontSize).toBe(20)
  })
})
