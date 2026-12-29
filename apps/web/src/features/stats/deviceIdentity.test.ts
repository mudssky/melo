import { beforeEach, describe, expect, it } from 'vitest'
import {
  detectDeviceMeta,
  formatListenedDuration,
  getLocalDeviceIdentity,
} from './deviceIdentity'

describe('deviceIdentity 设备识别与收听时长格式化', () => {
  beforeEach(() => {
    window.localStorage.clear()
  })

  it('按浏览器与系统识别可读默认设备名', () => {
    expect(
      detectDeviceMeta(
        'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0',
        false,
      ),
    ).toEqual({
      defaultName: 'Edge · Windows',
      platform: 'Windows',
      clientKind: 'web',
    })

    expect(
      detectDeviceMeta(
        'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15',
        true,
      ),
    ).toEqual({
      defaultName: 'Melo Desktop · macOS',
      platform: 'macOS',
      clientKind: 'tauri',
    })
  })

  it('生成并持久化稳定的本地 deviceId', () => {
    const first = getLocalDeviceIdentity()
    const second = getLocalDeviceIdentity()
    expect(first.deviceId).toBe(second.deviceId)
    expect(first.deviceId.startsWith('dev-')).toBe(true)
  })

  it('准确格式化收听时长', () => {
    expect(formatListenedDuration(42)).toBe('42 秒')
    expect(formatListenedDuration(185)).toBe('3 分 5 秒')
    expect(formatListenedDuration(900)).toBe('15 分钟')
    expect(formatListenedDuration(7500)).toBe('2 小时 5 分')
  })
})
