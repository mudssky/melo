import { beforeEach, describe, expect, it } from 'vitest'
import {
  type PlayableTrack,
  resolveInitialStreamQuality,
  usePlayerStore,
} from './playerStore'

const SAMPLE_TRACKS: PlayableTrack[] = [
  { id: 1, title: '风起之时', artist: '王子健', durationSeconds: 250 },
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

  it('支持在 browser 前端播放与 daemon 纯 Rust 引擎间切换并持久化', () => {
    usePlayerStore.getState().setOutputTarget('daemon')
    expect(usePlayerStore.getState().outputTarget).toBe('daemon')
    expect(window.localStorage.getItem('melo.v2.outputTarget')).toBe('daemon')
  })

  it('Web 端默认使用 balanced 省流档位，并支持切档持久化至 localStorage', () => {
    expect(resolveInitialStreamQuality()).toBe('balanced')
    usePlayerStore.getState().setStreamQuality('saver')
    expect(usePlayerStore.getState().streamQuality).toBe('saver')
    expect(window.localStorage.getItem('melo.v2.streamQuality')).toBe('saver')
    expect(resolveInitialStreamQuality()).toBe('saver')
  })
})
