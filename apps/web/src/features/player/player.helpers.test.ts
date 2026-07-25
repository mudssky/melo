import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import { songStreamUrl } from '@/api/library'
import { computeReconnectDelay, resolveWsUrl } from '@/api/ws'
import { formatTime } from '@/features/player/formatTime'
import {
  LocalAudioController,
  localAudioController,
} from '@/features/player/localAudio'
import {
  commandSeek,
  parsePlayerSnapshotMessage,
} from '@/features/player/usePlaybackSync'
import {
  EMPTY_SNAPSHOT,
  getDurationSeconds,
  getPositionSeconds,
  usePlaybackStore,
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
    const url = resolveWsUrl('/api/ws/player')
    expect(url.startsWith('ws://') || url.startsWith('wss://')).toBe(true)
    expect(url.includes('/api/ws/player')).toBe(true)
  })
})

describe('local stream url', () => {
  it('构造 songs/:id/stream 路径', () => {
    const url = songStreamUrl(42)
    expect(url.includes('/api/library/songs/42/stream')).toBe(true)
  })
})

describe('local audio controller', () => {
  let controller: LocalAudioController

  beforeEach(() => {
    controller = new LocalAudioController()
  })

  afterEach(() => {
    controller.dispose()
    usePlaybackStore.getState().reset()
  })

  it('加载 song 后记录 loadedSongId 与 src', () => {
    controller.loadSong(7, false)
    expect(controller.getLoadedSongId()).toBe(7)
    const audio = controller.ensureAudio()
    expect(audio.src.includes('/api/library/songs/7/stream')).toBe(true)
  })

  it('seek 写入 currentTime 并广播 position', () => {
    const positions: number[] = []
    controller.onPosition((seconds) => {
      positions.push(seconds)
    })
    controller.loadSong(1, false)
    controller.seek(12)
    expect(controller.getPosition()).toBe(12)
    expect(positions.at(-1)).toBe(12)
  })

  it('volume / mute 写入 audio 元素', () => {
    controller.setVolume(50)
    controller.setMuted(true)
    const audio = controller.ensureAudio()
    expect(audio.volume).toBeCloseTo(0.5)
    expect(audio.muted).toBe(true)
  })
})

describe('mode-aware commands', () => {
  afterEach(() => {
    localAudioController.dispose()
    usePlaybackStore.getState().reset()
  })

  it('local 模式 seek 写入 HTMLAudioElement 进度', async () => {
    usePlaybackStore.getState().setMode('local')
    usePlaybackStore.getState().applySnapshot({
      ...EMPTY_SNAPSHOT,
      current_song: { song_id: 3, title: 'Local', duration_seconds: 30 },
    })
    localAudioController.loadSong(3, false)
    await commandSeek(3.5)
    expect(localAudioController.getPosition()).toBe(3.5)
  })

  it('setMode 在 store 中切换 remote/local', () => {
    expect(usePlaybackStore.getState().mode).toBe('remote')
    usePlaybackStore.getState().setMode('local')
    expect(usePlaybackStore.getState().mode).toBe('local')
    usePlaybackStore.getState().setMode('remote')
    expect(usePlaybackStore.getState().mode).toBe('remote')
  })
})
