import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  buildSongArtworkUrl,
  buildSongStreamUrl,
  buildWsUrl,
  bumpSongArtworkRevision,
  detectPreferredStreamFormat,
  ensureMediaTicket,
  formatStreamQualityLabel,
  getApiToken,
  PLAYLIST_EXPORT_FORMATS,
  parseDownloadFilename,
  resetPreferredStreamFormatCache,
  resetSongArtworkRevisions,
  setApiBaseUrl,
  setApiToken,
  setLoginToken,
  unwrapApiData,
} from './client'

describe('api/client URL 与单 Bearer Token 组装', () => {
  beforeEach(() => {
    window.localStorage.clear()
    resetPreferredStreamFormatCache()
    resetSongArtworkRevisions()
  })

  it('同源免登模式生成不带 token 参数的流与封面 URL（支持格式与偏移）', () => {
    expect(buildSongStreamUrl(42)).toBe('/api/library/songs/42/stream')
    expect(buildSongStreamUrl(42, 'balanced')).toBe(
      '/api/library/songs/42/stream?quality=balanced',
    )
    expect(
      buildSongStreamUrl(42, 'balanced', {
        format: 'opus',
        offsetSeconds: 36.5,
      }),
    ).toBe(
      '/api/library/songs/42/stream?quality=balanced&format=opus&offset=36.50',
    )
    // 原音质直出不附带转码 format 参数
    expect(
      buildSongStreamUrl(42, 'original', { format: 'opus', offsetSeconds: 0 }),
    ).toBe('/api/library/songs/42/stream?quality=original')
    // 附带有效版本指纹 v 以启用浏览器原生磁盘缓存，忽略 0 / 空值
    expect(
      buildSongStreamUrl(42, 'balanced', {
        format: 'opus',
        version: 1735520000,
      }),
    ).toBe(
      '/api/library/songs/42/stream?quality=balanced&format=opus&v=1735520000',
    )
    expect(
      buildSongStreamUrl(42, 'original', { version: '  1735520001  ' }),
    ).toBe('/api/library/songs/42/stream?quality=original&v=1735520001')
    expect(buildSongStreamUrl(42, 'balanced', { version: 0 })).toBe(
      '/api/library/songs/42/stream?quality=balanced',
    )
    expect(buildSongStreamUrl(42, 'balanced', { version: null })).toBe(
      '/api/library/songs/42/stream?quality=balanced',
    )
    expect(buildSongArtworkUrl(42, 'full')).toBe(
      '/api/library/songs/42/artwork?size=full',
    )
    // 换图后仅目标歌曲附带 v 版本戳穿透浏览器 24h 旧缓存，其他歌曲 URL 保持不变
    const rev42 = bumpSongArtworkRevision(42)
    expect(buildSongArtworkUrl(42, 'thumb')).toBe(
      `/api/library/songs/42/artwork?size=thumb&v=${rev42}`,
    )
    expect(buildSongArtworkUrl(43, 'thumb')).toBe(
      '/api/library/songs/43/artwork?size=thumb',
    )
    // 全局刷新（目录级封面/批量回写）后所有歌曲均获得最新版本号
    const globalRev = bumpSongArtworkRevision()
    expect(globalRev).toBeGreaterThan(rev42)
    expect(buildSongArtworkUrl(43, 'full')).toBe(
      `/api/library/songs/43/artwork?size=full&v=${globalRev}`,
    )
  })

  it('detectPreferredStreamFormat 按 canPlayType 优先 opus 否则回退 mp3', () => {
    const spy = vi
      .spyOn(HTMLMediaElement.prototype, 'canPlayType')
      .mockReturnValue('probably')
    expect(detectPreferredStreamFormat()).toBe('opus')
    spy.mockRestore()

    resetPreferredStreamFormatCache()
    const spyFallback = vi
      .spyOn(HTMLMediaElement.prototype, 'canPlayType')
      .mockReturnValue('')
    expect(detectPreferredStreamFormat()).toBe('mp3')
    spyFallback.mockRestore()
  })

  it('formatStreamQualityLabel 按实际编码输出精确码率标签', () => {
    expect(formatStreamQualityLabel('saver', 'opus').compact).toBe(
      '省流 · Opus 96k',
    )
    expect(formatStreamQualityLabel('balanced', 'opus').compact).toBe(
      '均衡 · Opus 160k',
    )
    expect(formatStreamQualityLabel('high', 'opus').compact).toBe(
      '高音质 · Opus 256k',
    )
    expect(formatStreamQualityLabel('balanced', 'mp3').compact).toBe(
      '均衡 · MP3 192k',
    )
    expect(formatStreamQualityLabel('original', 'opus').compact).toBe(
      '原音质 · 无损直出',
    )
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('媒体和 WS URL 只携带短期票据，过期与切换服务后不复用', async () => {
    vi.useFakeTimers()
    setApiBaseUrl('https://music.example.com/')
    setApiToken('my-secret-token')
    expect(buildSongStreamUrl(7)).not.toContain('token=')
    const fetch = vi.fn(async (request: Request) => {
      expect(request.headers.get('authorization')).toBe(
        'Bearer my-secret-token',
      )
      expect(request.credentials).toBe('omit')
      return Response.json(
        {
          code: 0,
          msg: 'ok',
          data: { auth_enabled: true, authenticated: true },
        },
        { headers: { 'x-melo-media-ticket': 'read-only' } },
      )
    })
    vi.stubGlobal('fetch', fetch)
    await ensureMediaTicket()
    expect(buildSongStreamUrl(7)).toBe(
      'https://music.example.com/api/library/songs/7/stream?token=read-only',
    )
    expect(buildSongStreamUrl(7, 'saver')).toBe(
      'https://music.example.com/api/library/songs/7/stream?quality=saver&token=read-only',
    )
    expect(buildSongArtworkUrl(7)).toContain('token=read-only')
    expect(buildWsUrl('/api/ws/audio/meter')).toBe(
      'wss://music.example.com/api/ws/audio/meter?token=read-only',
    )
    vi.advanceTimersByTime(30 * 60_000)
    await ensureMediaTicket()
    expect(fetch).toHaveBeenCalledTimes(2)
    setApiBaseUrl('https://other.example.com')
    expect(buildSongStreamUrl(7)).not.toContain('token=')
  })

  it('解锁远端时不隐式持久化访问令牌', () => {
    setApiBaseUrl('https://music.example.com')
    setLoginToken('in-memory')
    expect(getApiToken()).toBe('in-memory')
    expect(window.localStorage.getItem('melo.v2.apiToken')).toBeNull()
    setApiBaseUrl('https://other.example.com')
    expect(getApiToken()).toBe('')
  })

  it('unwrapApiData 正确解包成功载荷并在业务码非 0 时抛错', () => {
    expect(
      unwrapApiData({ data: { code: 0, msg: 'ok', data: { id: 1 } } }),
    ).toEqual({
      id: 1,
    })
    expect(() =>
      unwrapApiData({
        data: { code: 1403, msg: 'library_read_only', data: null },
      }),
    ).toThrow('library_read_only')
  })

  it('parseDownloadFilename 正确解析 RFC 5987 中文文件名并包含完整 5 种导出格式', () => {
    expect(
      parseDownloadFilename(
        'attachment; filename="playlist.m3u8"; filename*=UTF-8\'\'%E5%9B%BDV%E7%B2%BE%E9%80%89.m3u8',
        'fallback.m3u8',
      ),
    ).toBe('国V精选.m3u8')
    expect(
      parseDownloadFilename('attachment; filename="MyList.json"', 'a.json'),
    ).toBe('MyList.json')
    expect(parseDownloadFilename(null, 'fallback.csv')).toBe('fallback.csv')
    expect(PLAYLIST_EXPORT_FORMATS.map((item) => item.format)).toEqual([
      'm3u8',
      'json',
      'pls',
      'xspf',
      'csv',
    ])
  })
})
