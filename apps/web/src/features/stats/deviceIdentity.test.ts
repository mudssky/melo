import { beforeEach, describe, expect, it } from 'vitest'
import {
  detectDeviceMeta,
  formatListenedDuration,
  getLocalDeviceIdentity,
  shouldSyncListeningHeartbeat,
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

  it('按 15s 首次落库与 30s 周期心跳规则决策，与有效播放阈值解耦', () => {
    // 周期巡检：未满 15s 不建记录，满 15s 首次落库
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 14.9,
        hasEventId: false,
        lastSyncedSeconds: 0,
        reason: 'tick',
      }),
    ).toBe(false)
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 15,
        hasEventId: false,
        lastSyncedSeconds: 0,
        reason: 'tick',
      }),
    ).toBe(true)

    // 已落库后按 30s 周期刷新
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 44,
        hasEventId: true,
        lastSyncedSeconds: 15,
        reason: 'tick',
      }),
    ).toBe(false)
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 45,
        hasEventId: true,
        lastSyncedSeconds: 15,
        reason: 'tick',
      }),
    ).toBe(true)

    // 暂停：起播极短按暂停不提前记跳过；已落库且增量 >=2s 立即原地同步
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 4,
        hasEventId: false,
        lastSyncedSeconds: 0,
        reason: 'pause',
      }),
    ).toBe(false)
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 18,
        hasEventId: true,
        lastSyncedSeconds: 15,
        reason: 'pause',
      }),
    ).toBe(true)
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 16,
        hasEventId: true,
        lastSyncedSeconds: 15,
        reason: 'pause',
      }),
    ).toBe(false)

    // 切歌/播完结束：>=1.5s 或已落库或自然播完均必须收尾
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 1,
        hasEventId: false,
        lastSyncedSeconds: 0,
        reason: 'finalize',
      }),
    ).toBe(false)
    expect(
      shouldSyncListeningHeartbeat({
        listenedSeconds: 3,
        hasEventId: false,
        lastSyncedSeconds: 0,
        reason: 'finalize',
      }),
    ).toBe(true)
  })
})
