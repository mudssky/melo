import { describe, expect, it } from 'vitest'

import { computeReconnectDelay, resolveWsUrl } from '@/api/ws'
import { formatTime } from '@/features/player/formatTime'
import { parsePlayerSnapshotMessage } from '@/features/player/usePlaybackSync'
import {
  EMPTY_SNAPSHOT,
  getDurationSeconds,
  getPositionSeconds,
} from '@/stores/playbackStore'

describe('formatTime', () => {
  it('格式化分秒与小时', () => {
    expect(formatTime(0)).toBe('0:00')
    expect(formatTime(65)).toBe('1:05')
    expect(formatTime(3661)).toBe('1:01:01')
    expect(formatTime(Number.NaN)).toBe('0:00')
  })
})

describe('playback helpers', () => {
  it('从快照读取进度与时长', () => {
    const snapshot = {
      ...EMPTY_SNAPSHOT,
      position_seconds: 12.5,
      current_song: {
        song_id: 1,
        title: 'A',
        duration_seconds: 100,
      },
    }
    expect(getPositionSeconds(snapshot)).toBe(12.5)
    expect(getDurationSeconds(snapshot)).toBe(100)
  })

  it('解析合法 WS 快照消息', () => {
    const raw = JSON.stringify({
      ...EMPTY_SNAPSHOT,
      playback_state: 'playing',
      version: 3,
    })
    const parsed = parsePlayerSnapshotMessage(raw)
    expect(parsed?.playback_state).toBe('playing')
    expect(parsed?.version).toBe(3)
    expect(parsePlayerSnapshotMessage('not-json')).toBeNull()
  })
})

describe('ws helpers', () => {
  it('指数退避不超过上限', () => {
    const d0 = computeReconnectDelay(0, 500, 15_000)
    const d5 = computeReconnectDelay(5, 500, 15_000)
    expect(d0).toBeGreaterThanOrEqual(500)
    expect(d0).toBeLessThan(1000)
    expect(d5).toBeLessThanOrEqual(15_000)
  })

  it('根据 baseURL 生成 ws URL', () => {
    // getBaseUrl 默认 127.0.0.1:38123
    const url = resolveWsUrl('/api/ws/player')
    expect(url.startsWith('ws://') || url.startsWith('wss://')).toBe(true)
    expect(url.includes('/api/ws/player')).toBe(true)
  })
})
