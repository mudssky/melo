import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  loadPersistedPlayerSession,
  type PlayableTrack,
  resolveInitialOutputTarget,
  resolveInitialStreamQuality,
  savePersistedPlayerSession,
  usePlayerStore,
} from './playerStore'

const SAMPLE_TRACKS: PlayableTrack[] = [
  {
    id: 1,
    title: '风起之时',
    artist: '王子健',
    durationSeconds: 250,
    fileMtime: 1735520000,
  },
  { id: 2, title: 'Blue Bird', artist: 'Ikimonogakari', durationSeconds: 212 },
  { id: 3, title: '红豆', artist: '王菲', durationSeconds: 259 },
]

describe('playerStore 播放列表与双出声通道模型', () => {
  beforeEach(() => {
    window.localStorage.clear()
    usePlayerStore.setState({
      outputTarget: 'browser',
      playlistLabel: '全部歌曲',
      tracks: [],
      currentIndex: -1,
      isPlaying: false,
      positionSeconds: 0,
      durationSeconds: 0,
      repeatMode: 'list',
      seekRequest: null,
    })
  })

  it('playFromList 直接以当前歌单/曲库作为播放列表并从点击处起播', () => {
    usePlayerStore.getState().playFromList(SAMPLE_TRACKS, 1, '歌单 · 夏日精选')
    const state = usePlayerStore.getState()
    expect(state.playlistLabel).toBe('歌单 · 夏日精选')
    expect(state.currentIndex).toBe(1)
    expect(state.tracks[state.currentIndex]?.title).toBe('Blue Bird')
    expect(state.isPlaying).toBe(true)
  })

  it('insertPlayNext 将目标曲目插播到当前曲目之后', () => {
    usePlayerStore
      .getState()
      .playFromList(SAMPLE_TRACKS.slice(0, 2), 0, '全部歌曲')
    const third = SAMPLE_TRACKS[2]
    if (!third) throw new Error('missing fixture')
    usePlayerStore.getState().insertPlayNext(third)

    const ids = usePlayerStore.getState().tracks.map((t) => t.id)
    expect(ids).toEqual([1, 3, 2])
  })

  it('单曲循环自动切歌时回到 0 秒，手动点下一首则正常切下一首', () => {
    usePlayerStore.getState().playFromList(SAMPLE_TRACKS, 0, '全部歌曲')
    usePlayerStore.setState({ repeatMode: 'one', positionSeconds: 180 })

    usePlayerStore.getState().stepNext(true)
    expect(usePlayerStore.getState().currentIndex).toBe(0)
    expect(usePlayerStore.getState().positionSeconds).toBe(0)

    usePlayerStore.getState().stepNext(false)
    expect(usePlayerStore.getState().currentIndex).toBe(1)
  })

  it('播放超过 4 秒后点上一首优先回到本曲开头，否则切到上一曲', () => {
    usePlayerStore.getState().playFromList(SAMPLE_TRACKS, 1, '全部歌曲')
    usePlayerStore.setState({ positionSeconds: 12 })

    usePlayerStore.getState().stepPrev()
    expect(usePlayerStore.getState().currentIndex).toBe(1)
    expect(usePlayerStore.getState().positionSeconds).toBe(0)

    usePlayerStore.getState().stepPrev()
    expect(usePlayerStore.getState().currentIndex).toBe(0)
  })

  it('支持在 browser 与 remote-daemon 间切换并持久化，Web 端自动拦截 desktop-native', () => {
    usePlayerStore.getState().setOutputTarget('remote-daemon')
    expect(usePlayerStore.getState().outputTarget).toBe('remote-daemon')
    expect(window.localStorage.getItem('melo.v2.outputTarget')).toBe(
      'remote-daemon',
    )

    // 非 Tauri Web 浏览器不允许停留在 desktop-native
    usePlayerStore.getState().setOutputTarget('desktop-native')
    expect(usePlayerStore.getState().outputTarget).toBe('browser')
  })

  it('兼容迁移旧版 localStorage 中的 daemon 值：Web 迁为 remote-daemon，Tauri 桌面迁为 desktop-native', () => {
    window.localStorage.setItem('melo.v2.outputTarget', 'daemon')
    expect(resolveInitialOutputTarget()).toBe('remote-daemon')
    expect(window.localStorage.getItem('melo.v2.outputTarget')).toBe(
      'remote-daemon',
    )

    const win = window as unknown as { __TAURI_INTERNALS__?: object }
    win.__TAURI_INTERNALS__ = {}
    try {
      window.localStorage.setItem('melo.v2.outputTarget', 'daemon')
      expect(resolveInitialOutputTarget()).toBe('desktop-native')
      expect(window.localStorage.getItem('melo.v2.outputTarget')).toBe(
        'desktop-native',
      )

      window.localStorage.removeItem('melo.v2.outputTarget')
      expect(resolveInitialOutputTarget()).toBe('desktop-native')
    } finally {
      delete win.__TAURI_INTERNALS__
    }
  })

  it('syncFromNativePlayback 同步 Rust 原生引擎的自动切歌、进度与引擎状态', () => {
    usePlayerStore.getState().playFromList(SAMPLE_TRACKS, 0, '全部歌曲')
    usePlayerStore.getState().syncFromNativePlayback({
      currentIndex: 2,
      isPlaying: true,
      positionSeconds: 18.5,
      durationSeconds: 259,
      audioStatus: {
        configured_device: 'USB DAC',
        active_device: 'USB DAC',
        exclusive_mode: true,
        exclusive_active: false,
        source_spec: {
          sample_rate: 96000,
          channels: 2,
          bit_depth: 24,
          codec: 'flac',
          duration_seconds: 259,
        },
        output_sample_rate: 96000,
        output_channels: 2,
        resampled: false,
      },
    })
    const state = usePlayerStore.getState()
    expect(state.currentIndex).toBe(2)
    expect(state.positionSeconds).toBeCloseTo(18.5, 1)
    expect(state.durationSeconds).toBe(259)
    expect(state.nativeAudioStatus?.active_device).toBe('USB DAC')
    expect(state.nativeAudioStatus?.source_spec?.sample_rate).toBe(96000)
  })

  it('Web 端默认使用 balanced 省流档位，并支持切档持久化至 localStorage', () => {
    expect(resolveInitialStreamQuality()).toBe('balanced')
    usePlayerStore.getState().setStreamQuality('saver')
    expect(usePlayerStore.getState().streamQuality).toBe('saver')
    expect(window.localStorage.getItem('melo.v2.streamQuality')).toBe('saver')
    expect(resolveInitialStreamQuality()).toBe('saver')
  })

  it('播放列表、当前曲目、断点进度、音量与循环模式会持久化并在刷新后完整恢复', () => {
    const store = usePlayerStore.getState()
    store.playFromList(SAMPLE_TRACKS, 1, '歌单 · 通勤')
    store.setVolume(64)
    store.cycleRepeatMode()
    store.seekTo(73.4)
    store.setImmersiveOpen(true)

    const restored = loadPersistedPlayerSession()
    expect(restored.playlistLabel).toBe('歌单 · 通勤')
    expect(restored.tracks.map((t) => t.id)).toEqual([1, 2, 3])
    expect(restored.tracks[0]?.fileMtime).toBe(1735520000)
    expect(restored.tracks[1]?.fileMtime).toBeNull()
    expect(restored.currentIndex).toBe(1)
    expect(restored.positionSeconds).toBeCloseTo(73.4, 1)
    expect(restored.volume).toBe(64)
    expect(restored.repeatMode).toBe('one')
    expect(restored.immersiveOpen).toBe(true)
  })

  it('非法或越界的本地存储快照会安全夹紧而不崩溃', () => {
    savePersistedPlayerSession({
      playlistLabel: '测试',
      tracks: SAMPLE_TRACKS,
      currentIndex: 99,
      positionSeconds: 9999,
      durationSeconds: 250,
      volume: 150,
      muted: true,
      repeatMode: 'shuffle',
      immersiveOpen: true,
    })
    const restored = loadPersistedPlayerSession()
    expect(restored.currentIndex).toBe(0)
    expect(restored.positionSeconds).toBe(250)
    expect(restored.volume).toBe(100)
    expect(restored.muted).toBe(true)
    expect(restored.repeatMode).toBe('shuffle')
  })

  it('高频进度同步、音量与切歌仅写入百字节 playerState，不重序列化整份曲目列表', () => {
    const store = usePlayerStore.getState()
    store.playFromList(SAMPLE_TRACKS, 0, '全部歌曲')
    const initialSessionRaw = window.localStorage.getItem(
      'melo.v2.playerSession',
    )
    expect(initialSessionRaw).toBeTruthy()

    const setItemSpy = vi.spyOn(Storage.prototype, 'setItem')
    try {
      store.syncClock(42.5, 250)
      store.setVolume(55)
      store.selectIndex(2)
      store.seekTo(88.2)

      const writtenKeys = setItemSpy.mock.calls.map(([key]) => key)
      expect(writtenKeys).not.toContain('melo.v2.playerSession')
      expect(writtenKeys).toContain('melo.v2.playerState')

      const lightRaw = window.localStorage.getItem('melo.v2.playerState') ?? ''
      expect(lightRaw.length).toBeLessThan(300)
      expect(window.localStorage.getItem('melo.v2.playerSession')).toBe(
        initialSessionRaw,
      )

      const restored = loadPersistedPlayerSession()
      expect(restored.currentIndex).toBe(2)
      expect(restored.positionSeconds).toBeCloseTo(88.2, 1)
      expect(restored.volume).toBe(55)
      expect(restored.tracks.map((t) => t.id)).toEqual([1, 2, 3])
    } finally {
      setItemSpy.mockRestore()
    }
  })
})
