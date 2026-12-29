import { describe, expect, it } from 'vitest'
import {
  canSeekAudioNatively,
  resolveNextPrewarmTrackId,
} from './AudioPlaybackBridge'

function mockTimeRanges(endSeconds: number | null): TimeRanges {
  if (endSeconds == null) {
    return {
      length: 0,
      start: () => 0,
      end: () => 0,
    }
  }
  return {
    length: 1,
    start: () => 0,
    end: () => endSeconds,
  }
}

describe('AudioPlaybackBridge 流式 Seek 与下一首预热助手', () => {
  it('完整缓存/原文件且 seekable 覆盖目标时走原生瞬时 Seek', () => {
    expect(
      canSeekAudioNatively(
        { duration: 240, seekable: mockTimeRanges(240) },
        0,
        120,
      ),
    ).toBe(true)
  })

  it('实时 chunked 流（duration=Infinity）允许缓冲内回拖，超出缓冲则改走服务端 offset Seek', () => {
    const liveAudio = {
      duration: Number.POSITIVE_INFINITY,
      seekable: mockTimeRanges(18),
    }
    expect(canSeekAudioNatively(liveAudio, 0, 10)).toBe(true)
    expect(canSeekAudioNatively(liveAudio, 0, 90)).toBe(false)
    expect(canSeekAudioNatively(liveAudio, 30, 10)).toBe(false)
  })

  it('仅列表顺序模式且多曲目时计算下一首预热 ID', () => {
    const tracks = [
      { id: 1, title: 'A', artist: 'X' },
      { id: 2, title: 'B', artist: 'Y' },
      { id: 3, title: 'C', artist: 'Z' },
    ]
    expect(resolveNextPrewarmTrackId(tracks, 0, 'list')).toBe(2)
    expect(resolveNextPrewarmTrackId(tracks, 2, 'list')).toBe(1)
    expect(resolveNextPrewarmTrackId(tracks, 0, 'one')).toBeNull()
    expect(resolveNextPrewarmTrackId(tracks, 0, 'shuffle')).toBeNull()
    expect(resolveNextPrewarmTrackId([tracks[0]], 0, 'list')).toBeNull()
  })
})
