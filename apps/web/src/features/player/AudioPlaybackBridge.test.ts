import { describe, expect, it } from 'vitest'
import { setApiBaseUrl, setApiToken } from '../../api/client'
import {
  buildNativeQueueTracks,
  canSeekAudioNatively,
  resolveNextPrewarmTrackId,
  resolveResumePosition,
  shouldUseServerStreamOffset,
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

  it('根据探测交付模式决定走本地 Range 续播还是服务端 offset 实时流', () => {
    // 原档与接近开头位置始终走本地定位
    expect(shouldUseServerStreamOffset('original', 90, 'original')).toBe(false)
    expect(
      shouldUseServerStreamOffset('balanced', 0.2, 'transcoded-live'),
    ).toBe(false)
    // 直通 MP3 / 磁盘缓存命中 / 无 ffmpeg 降级：服务端支持 HTTP Range，禁止盲传 offset
    expect(shouldUseServerStreamOffset('high', 90, 'passthrough')).toBe(false)
    expect(
      shouldUseServerStreamOffset('balanced', 90, 'transcoded-cache'),
    ).toBe(false)
    expect(shouldUseServerStreamOffset('saver', 90, 'fallback-original')).toBe(
      false,
    )
    // 未缓存实时流走服务端 ?offset= 毫秒起播
    expect(shouldUseServerStreamOffset('balanced', 90, 'transcoded-live')).toBe(
      true,
    )
    expect(shouldUseServerStreamOffset('saver', 90, null)).toBe(true)
  })

  it('切音质与连切场景准确保留真实进度，不回退到 0 秒', () => {
    // 正在播放偏移实时流（60s 起点 + 25s 播放）
    expect(
      resolveResumePosition({
        preserveLivePosition: true,
        pendingSeek: null,
        streamOffset: 60,
        audioCurrentTime: 25,
        audioReadyState: 4,
        persistedPosition: 84,
      }),
    ).toBe(85)

    // 快速连续切换音质：上一次 pendingSeek 尚未落位，el.currentTime 暂时为 0，必须保留 92s
    expect(
      resolveResumePosition({
        preserveLivePosition: true,
        pendingSeek: 92,
        streamOffset: 0,
        audioCurrentTime: 0,
        audioReadyState: 0,
        persistedPosition: 92,
      }),
    ).toBe(92)

    // 首次加载新歌（无断点）：从 0 秒开始
    expect(
      resolveResumePosition({
        preserveLivePosition: false,
        pendingSeek: 92,
        streamOffset: 0,
        audioCurrentTime: 0,
        audioReadyState: 0,
        persistedPosition: 0,
      }),
    ).toBe(0)

    // 刷新页面恢复断点后点播：沿用持久化秒数
    expect(
      resolveResumePosition({
        preserveLivePosition: false,
        pendingSeek: null,
        streamOffset: 0,
        audioCurrentTime: 0,
        audioReadyState: 0,
        persistedPosition: 108.5,
      }),
    ).toBe(108.5)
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

  it('远端模式构造原生队列曲目时透传 profile_id / artwork_url / lyrics_url 与缓存音质策略', () => {
    setApiBaseUrl('http://nas.example.local')
    setApiToken('demo-token')
    const remoteItems = buildNativeQueueTracks(
      [
        {
          id: 42,
          title: '晴天',
          artist: '周杰伦',
          album: '叶惠美',
          durationSeconds: 269,
          audioHash: 'abc123',
          sourceFormat: 'flac',
        },
      ],
      'original',
      { connectionMode: 'remote', activeProfileId: 'srv-nas' },
    )
    expect(remoteItems).toHaveLength(1)
    expect(remoteItems[0]?.profile_id).toBe('srv-nas')
    expect(remoteItems[0]?.audio_hash).toBe('abc123')
    expect(remoteItems[0]?.artwork_url).toContain(
      '/api/library/songs/42/artwork',
    )
    expect(remoteItems[0]?.lyrics_url).toBe(
      'http://nas.example.local/api/library/songs/42/lyrics',
    )
    expect(remoteItems[0]?.cache_quality).toBe('original')
    expect(remoteItems[0]?.cache_format).toBe('original')
    expect(remoteItems[0]?.auto_cache_on_play).toBeNull()

    // 本地模式下不启用远端离线缓存写入，且强制原音质无损直读不触发转码
    const localItems = buildNativeQueueTracks(
      [{ id: 42, title: '晴天', artist: '周杰伦' }],
      'saver',
      { connectionMode: 'local', activeProfileId: null },
    )
    expect(localItems[0]?.profile_id).toBeNull()
    expect(localItems[0]?.artwork_url).toBeNull()
    expect(localItems[0]?.lyrics_url).toBeNull()
    expect(localItems[0]?.auto_cache_on_play).toBe(false)
    expect(localItems[0]?.stream_url).not.toContain('quality=saver')
    expect(localItems[0]?.stream_url).not.toContain('format=mp3')
    setApiToken('')
    setApiBaseUrl('')
  })
})
