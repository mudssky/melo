import { beforeEach, describe, expect, it } from 'vitest'
import {
  buildSongArtworkUrl,
  buildSongStreamUrl,
  buildWsUrl,
  setApiBaseUrl,
  setApiToken,
  unwrapApiData,
} from './client'

describe('api/client URL 与单 Bearer Token 组装', () => {
  beforeEach(() => {
    window.localStorage.clear()
  })

  it('同源免登模式生成不带 token 参数的流与封面 URL', () => {
    expect(buildSongStreamUrl(42)).toBe('/api/library/songs/42/stream')
    expect(buildSongArtworkUrl(42, 'full')).toBe(
      '/api/library/songs/42/artwork?size=full',
    )
  })

  it('配置远端地址与单 Bearer Token 时自动附加鉴权参数与 WS 协议转换', () => {
    setApiBaseUrl('https://music.example.com/')
    setApiToken('my-secret-token')
    expect(buildSongStreamUrl(7)).toBe(
      'https://music.example.com/api/library/songs/7/stream?token=my-secret-token',
    )
    expect(buildWsUrl('/api/ws/audio/meter')).toBe(
      'wss://music.example.com/api/ws/audio/meter?token=my-secret-token',
    )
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
})
