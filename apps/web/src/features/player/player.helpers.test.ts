import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import * as libraryApi from '@/api/library'
import { type LibrarySongDetail, songStreamUrl } from '@/api/library'
import * as playerApi from '@/api/player'
import * as queueApi from '@/api/queue'
import type { PlayerSnapshot } from '@/api/types'
import { computeReconnectDelay, resolveWsUrl } from '@/api/ws'
import { formatTime } from '@/features/player/formatTime'
import {
  LocalAudioController,
  localAudioController,
} from '@/features/player/localAudio'
import { executePlayNow, resolvePlayNowPlan } from '@/features/player/playNow'
import {
  clockFromSnapshot,
  displayRemotePosition,
  interpolateSnapshotPosition,
} from '@/features/player/remotePosition'
import { resolveLocalSongLoadPlan } from '@/features/player/useLocalAudio'
import {
  applyHydratedSnapshot,
  bootstrapPlayerSession,
  commandCycleQueuePlayMode,
  commandNext,
  commandPrev,
  commandSeek,
  nextQueuePlayMode,
  parsePlayerSnapshotMessage,
  queuePlayModeToApi,
  resolveQueuePlayMode,
} from '@/features/player/usePlaybackSync'
import {
  EMPTY_SNAPSHOT,
  getDurationSeconds,
  getPositionSeconds,
  isEmptyPlayerSession,
  LOCAL_POSITION_GUARD_MS,
  mergeIncomingSnapshot,
  PLAYBACK_MODE_STORAGE_KEY,
  readStoredPlaybackMode,
  resolveQueueEmptyMessage,
  shouldAutoplayOnSessionRestore,
  usePlaybackStore,
  writeStoredPlaybackMode,
} from '@/stores/playbackStore'

/**
 * 构造带当前曲的测试快照。
 *
 * @param overrides 覆盖字段
 * @returns 完整快照
 */
function makeSnapshot(overrides: Partial<PlayerSnapshot> = {}): PlayerSnapshot {
  return {
    ...EMPTY_SNAPSHOT,
    version: 1,
    ...overrides,
  }
}

/**
 * 构造库曲详情 mock。
 *
 * @param overrides 覆盖字段
 * @returns 详情
 */
function makeSongDetail(
  overrides: Partial<LibrarySongDetail> &
    Pick<LibrarySongDetail, 'id' | 'title' | 'path'>,
): LibrarySongDetail {
  return {
    lyrics_source_kind: 'none',
    duration_seconds: 180,
    ...overrides,
  }
}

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

describe('mergeIncomingSnapshot', () => {
  const base = makeSnapshot({
    version: 5,
    position_seconds: 42,
    position_fraction: 0.21,
    current_song: { song_id: 7, title: 'Keep', duration_seconds: 200 },
    playback_state: 'playing',
  })

  it('丢弃 version 更旧的帧', () => {
    const stale = makeSnapshot({
      version: 4,
      position_seconds: 0,
      current_song: base.current_song,
    })
    expect(
      mergeIncomingSnapshot(base, stale, {
        mode: 'local',
        localPositionGuardUntilMs: null,
        nowMs: 1_000,
      }),
    ).toBeNull()
  })

  it('local 同曲忽略入站 position', () => {
    const incoming = makeSnapshot({
      volume_percent: 30,
      version: 6,
      position_seconds: 0,
      position_fraction: 0,
      current_song: base.current_song,
      queue_len: 3,
    })
    const merged = mergeIncomingSnapshot(base, incoming, {
      mode: 'local',
      localPositionGuardUntilMs: null,
      nowMs: 1_000,
    })
    expect(merged?.position_seconds).toBe(42)
    expect(merged?.position_fraction).toBe(0.21)
    expect(merged?.volume_percent).toBe(30)
    expect(merged?.queue_len).toBe(3)
    expect(merged?.version).toBe(6)
  })

  it('local 换曲时接受新 position', () => {
    const incoming = makeSnapshot({
      version: 6,
      position_seconds: 0,
      current_song: { song_id: 99, title: 'Next', duration_seconds: 120 },
    })
    const merged = mergeIncomingSnapshot(base, incoming, {
      mode: 'local',
      localPositionGuardUntilMs: null,
      nowMs: 1_000,
    })
    expect(merged?.position_seconds).toBe(0)
    expect(merged?.current_song?.song_id).toBe(99)
  })

  it('保护窗内 remote 同曲也保留本地 position', () => {
    const incoming = makeSnapshot({
      version: 6,
      position_seconds: 1,
      position_fraction: 0.01,
      current_song: base.current_song,
      playback_state: 'playing',
    })
    const merged = mergeIncomingSnapshot(base, incoming, {
      mode: 'remote',
      localPositionGuardUntilMs: 5_000,
      nowMs: 1_000,
    })
    expect(merged?.position_seconds).toBe(42)
  })

  it('保护窗过期后 remote 接受入站 position', () => {
    const incoming = makeSnapshot({
      version: 6,
      position_seconds: 50,
      current_song: base.current_song,
    })
    const merged = mergeIncomingSnapshot(base, incoming, {
      mode: 'remote',
      localPositionGuardUntilMs: 500,
      nowMs: 1_000,
    })
    expect(merged?.position_seconds).toBe(50)
  })
})

describe('applySnapshot store integration', () => {
  afterEach(() => {
    usePlaybackStore.getState().reset()
  })

  it('local 模式 apply 后同曲 progress 不被 WS 清零', () => {
    const store = usePlaybackStore.getState()
    store.setMode('local')
    store.applySnapshot(
      makeSnapshot({
        version: 2,
        position_seconds: 33,
        current_song: { song_id: 1, title: 'A', duration_seconds: 100 },
      }),
    )
    store.applySnapshot(
      makeSnapshot({
        version: 3,
        position_seconds: 0,
        volume_percent: 40,
        current_song: { song_id: 1, title: 'A', duration_seconds: 100 },
      }),
    )
    const next = usePlaybackStore.getState().snapshot
    expect(next.position_seconds).toBe(33)
    expect(next.volume_percent).toBe(40)
  })

  it('更低 version 的快照被静默忽略', () => {
    const store = usePlaybackStore.getState()
    store.applySnapshot(
      makeSnapshot({
        version: 10,
        volume_percent: 70,
      }),
    )
    store.applySnapshot(
      makeSnapshot({
        version: 9,
        volume_percent: 10,
      }),
    )
    expect(usePlaybackStore.getState().snapshot.volume_percent).toBe(70)
    expect(usePlaybackStore.getState().snapshot.version).toBe(10)
  })

  it('armLocalPositionGuard 写入未来截止时间', () => {
    const before = Date.now()
    usePlaybackStore.getState().armLocalPositionGuard()
    const until = usePlaybackStore.getState().localPositionGuardUntilMs
    expect(until).not.toBeNull()
    if (until == null) {
      throw new Error('expected guard timestamp')
    }
    expect(until).toBeGreaterThanOrEqual(before + LOCAL_POSITION_GUARD_MS - 5)
  })
})

describe('resolvePlayNowPlan', () => {
  it('空队列走 add-play', () => {
    expect(resolvePlayNowPlan(EMPTY_SNAPSHOT, 1)).toEqual({ kind: 'add-play' })
  })

  it('已是当前曲走 play-index', () => {
    const plan = resolvePlayNowPlan(
      {
        ...EMPTY_SNAPSHOT,
        queue_len: 3,
        queue_index: 1,
        current_song: { song_id: 9, title: 'Now' },
      },
      9,
    )
    expect(plan).toEqual({ kind: 'play-index', index: 1 })
  })

  it('其他曲走 insert-play 到 current_index', () => {
    const plan = resolvePlayNowPlan(
      {
        ...EMPTY_SNAPSHOT,
        queue_len: 2,
        queue_index: 0,
        current_song: { song_id: 1, title: 'A' },
      },
      42,
    )
    expect(plan).toEqual({ kind: 'insert-play', index: 0 })
  })
})

describe('executePlayNow orchestration', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    localAudioController.dispose()
    usePlaybackStore.getState().reset()
  })

  it('local：手势内 loadSong，走 select 而非 play，并武装保护窗', async () => {
    usePlaybackStore.getState().setMode('local')
    usePlaybackStore.getState().applySnapshot(
      makeSnapshot({
        version: 1,
        queue_len: 1,
        queue_index: 0,
        current_song: { song_id: 1, title: 'Old', duration_seconds: 100 },
      }),
    )

    vi.spyOn(libraryApi, 'fetchSongDetail').mockResolvedValue(
      makeSongDetail({
        id: 42,
        title: 'Now',
        path: '/music/now.flac',
        duration_seconds: 180,
      }),
    )

    const callOrder: string[] = []
    const insertSpy = vi
      .spyOn(queueApi, 'insertQueueItem')
      .mockImplementation(async () => {
        callOrder.push('insert')
        return makeSnapshot({
          version: 2,
          queue_len: 2,
          queue_index: 0,
          current_song: { song_id: 42, title: 'Now', duration_seconds: 180 },
        })
      })
    const selectSpy = vi
      .spyOn(queueApi, 'selectQueueIndex')
      .mockImplementation(async () => {
        callOrder.push('select')
        return makeSnapshot({
          version: 2,
          queue_len: 2,
          queue_index: 0,
          current_song: { song_id: 42, title: 'Now', duration_seconds: 180 },
          position_seconds: 0,
        })
      })
    const playQueueSpy = vi.spyOn(queueApi, 'playQueueIndex')
    vi.spyOn(localAudioController, 'loadSong').mockImplementation(() => {
      callOrder.push('loadSong')
    })
    const loadAndPlaySpy = vi
      .spyOn(localAudioController, 'loadAndPlay')
      .mockResolvedValue()

    await executePlayNow(42, 'Now')

    expect(callOrder[0]).toBe('loadSong')
    expect(insertSpy).toHaveBeenCalled()
    expect(selectSpy).toHaveBeenCalled()
    expect(playQueueSpy).not.toHaveBeenCalled()
    expect(loadAndPlaySpy).toHaveBeenCalledWith(42)
    expect(usePlaybackStore.getState().localPositionGuardUntilMs).not.toBeNull()
    expect(usePlaybackStore.getState().snapshot.current_song?.song_id).toBe(42)
  })

  it('remote：走 playQueueIndex 启动服务器出声，不碰 local loadSong 手势链', async () => {
    usePlaybackStore.getState().setMode('remote')
    usePlaybackStore.getState().applySnapshot(
      makeSnapshot({
        version: 1,
        queue_len: 0,
      }),
    )

    vi.spyOn(libraryApi, 'fetchSongDetail').mockResolvedValue(
      makeSongDetail({
        id: 8,
        title: 'Server',
        path: '/music/s.flac',
        duration_seconds: 90,
      }),
    )
    vi.spyOn(queueApi, 'addQueueItems').mockResolvedValue(
      makeSnapshot({ version: 2, queue_len: 1 }),
    )
    const playSpy = vi.spyOn(queueApi, 'playQueueIndex').mockResolvedValue(
      makeSnapshot({
        version: 3,
        queue_len: 1,
        queue_index: 0,
        current_song: { song_id: 8, title: 'Server', duration_seconds: 90 },
        playback_state: 'playing',
      }),
    )
    const selectSpy = vi.spyOn(queueApi, 'selectQueueIndex')
    const loadSongSpy = vi.spyOn(localAudioController, 'loadSong')

    await executePlayNow(8, 'Server')

    expect(playSpy).toHaveBeenCalledWith(0)
    expect(selectSpy).not.toHaveBeenCalled()
    expect(loadSongSpy).not.toHaveBeenCalled()
  })
})

describe('skip + stream commands', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    localAudioController.dispose()
    usePlaybackStore.getState().reset()
  })

  it('local commandNext 使用 skip-next 而非 next，并 loadAndPlay', async () => {
    usePlaybackStore.getState().setMode('local')
    usePlaybackStore.getState().applySnapshot(
      makeSnapshot({
        version: 1,
        queue_len: 2,
        queue_index: 0,
        current_song: { song_id: 1, title: 'A', duration_seconds: 100 },
      }),
    )

    const skipSpy = vi.spyOn(playerApi, 'skipNextTrack').mockResolvedValue(
      makeSnapshot({
        version: 2,
        queue_len: 2,
        queue_index: 1,
        current_song: { song_id: 2, title: 'B', duration_seconds: 120 },
        position_seconds: 0,
      }),
    )
    const nextSpy = vi.spyOn(playerApi, 'nextTrack')
    const loadAndPlaySpy = vi
      .spyOn(localAudioController, 'loadAndPlay')
      .mockResolvedValue()

    const result = await commandNext()

    expect(skipSpy).toHaveBeenCalledOnce()
    expect(nextSpy).not.toHaveBeenCalled()
    expect(loadAndPlaySpy).toHaveBeenCalledWith(2)
    expect(result?.current_song?.song_id).toBe(2)
    expect(usePlaybackStore.getState().localPositionGuardUntilMs).not.toBeNull()
  })

  it('local commandPrev 使用 skip-prev', async () => {
    usePlaybackStore.getState().setMode('local')
    const skipPrevSpy = vi.spyOn(playerApi, 'skipPrevTrack').mockResolvedValue(
      makeSnapshot({
        version: 4,
        queue_index: 0,
        current_song: { song_id: 9, title: 'Prev', duration_seconds: 80 },
      }),
    )
    const prevSpy = vi.spyOn(playerApi, 'prevTrack')
    vi.spyOn(localAudioController, 'loadAndPlay').mockResolvedValue()

    await commandPrev()

    expect(skipPrevSpy).toHaveBeenCalledOnce()
    expect(prevSpy).not.toHaveBeenCalled()
  })
})

describe('remote position interpolation', () => {
  it('playing 时按墙钟前进，pause 时冻结', () => {
    const playing = {
      ...EMPTY_SNAPSHOT,
      playback_state: 'playing',
      position_seconds: 10,
      current_song: { song_id: 1, title: 'A', duration_seconds: 100 },
      version: 2,
    }
    expect(interpolateSnapshotPosition(playing, 1_000, 1_000)).toBe(10)
    expect(interpolateSnapshotPosition(playing, 1_000, 6_000)).toBe(15)

    const paused = { ...playing, playback_state: 'paused' }
    const clock = clockFromSnapshot(paused, 1_000)
    expect(displayRemotePosition(clock, 9_000, 100)).toBe(10)
  })
})

describe('queue play mode cycle', () => {
  it('三种循环：列表→单曲→随机→列表；off 也视为列表', () => {
    expect(resolveQueuePlayMode('off', false)).toBe('list')
    expect(resolveQueuePlayMode('all', false)).toBe('list')
    expect(resolveQueuePlayMode('one', false)).toBe('one')
    expect(resolveQueuePlayMode('off', true)).toBe('shuffle')
    expect(resolveQueuePlayMode('all', true)).toBe('shuffle')

    expect(nextQueuePlayMode('list')).toBe('one')
    expect(nextQueuePlayMode('one')).toBe('shuffle')
    expect(nextQueuePlayMode('shuffle')).toBe('list')
  })

  it('映射 API：随机同时开列表循环', () => {
    expect(queuePlayModeToApi('list')).toEqual({
      repeat_mode: 'all',
      shuffle_enabled: false,
    })
    expect(queuePlayModeToApi('one')).toEqual({
      repeat_mode: 'one',
      shuffle_enabled: false,
    })
    expect(queuePlayModeToApi('shuffle')).toEqual({
      repeat_mode: 'all',
      shuffle_enabled: true,
    })
  })

  it('commandCycleQueuePlayMode 调 mode API 切到下一态', async () => {
    const modeSpy = vi.spyOn(playerApi, 'setPlayerMode').mockResolvedValue(
      makeSnapshot({
        version: 2,
        repeat_mode: 'one',
        shuffle_enabled: false,
      }),
    )

    await commandCycleQueuePlayMode('all', false)

    expect(modeSpy).toHaveBeenCalledWith({
      repeat_mode: 'one',
      shuffle_enabled: false,
    })
    modeSpy.mockRestore()
  })
})

describe('resolveLocalSongLoadPlan', () => {
  it('无当前曲时不 pause、不 load', () => {
    expect(resolveLocalSongLoadPlan(1, null, true, true)).toBeNull()
    expect(resolveLocalSongLoadPlan(1, undefined, true, true)).toBeNull()
  })

  it('同曲不重复 load', () => {
    expect(resolveLocalSongLoadPlan(5, 5, true, false)).toBeNull()
  })

  it('换曲时保留 play intent 决定 autoplay', () => {
    expect(resolveLocalSongLoadPlan(1, 2, true, false)).toEqual({
      songId: 2,
      autoplay: true,
    })
    expect(resolveLocalSongLoadPlan(1, 2, false, true)).toEqual({
      songId: 2,
      autoplay: true,
    })
    expect(resolveLocalSongLoadPlan(1, 2, false, false)).toEqual({
      songId: 2,
      autoplay: false,
    })
  })
})

describe('playback mode storage', () => {
  afterEach(() => {
    localStorage.clear()
    localAudioController.dispose()
    usePlaybackStore.getState().reset()
  })

  it('默认与非法值回退 local', () => {
    localStorage.clear()
    expect(readStoredPlaybackMode()).toBe('local')
    localStorage.setItem(PLAYBACK_MODE_STORAGE_KEY, 'nope')
    expect(readStoredPlaybackMode()).toBe('local')
  })

  it('setMode 持久化 remote/local', () => {
    usePlaybackStore.getState().setMode('remote')
    expect(localStorage.getItem(PLAYBACK_MODE_STORAGE_KEY)).toBe('remote')
    expect(readStoredPlaybackMode()).toBe('remote')
    writeStoredPlaybackMode('local')
    expect(readStoredPlaybackMode()).toBe('local')
  })

  it('local→remote 时 pause 本地 audio 并带上当前进度', () => {
    usePlaybackStore.getState().setMode('local')
    usePlaybackStore.getState().applySnapshot(
      makeSnapshot({
        version: 2,
        current_song: { song_id: 3, title: 'X', duration_seconds: 100 },
        position_seconds: 10,
      }),
    )
    localAudioController.loadSong(3, false)
    localAudioController.seek(55)
    const pauseSpy = vi.spyOn(localAudioController, 'pause')

    usePlaybackStore.getState().setMode('remote')

    expect(pauseSpy).toHaveBeenCalled()
    expect(usePlaybackStore.getState().mode).toBe('remote')
    expect(usePlaybackStore.getState().snapshot.position_seconds).toBe(55)
  })
})

describe('ws helpers / reconnect', () => {
  it('指数退避不超过上限', () => {
    const d0 = computeReconnectDelay(0, 500, 15_000)
    const d5 = computeReconnectDelay(5, 500, 15_000)
    expect(d0).toBeGreaterThanOrEqual(500)
    expect(d0).toBeLessThan(1000)
    expect(d5).toBeLessThanOrEqual(15_000)
  })

  it('attempt 增大时延迟非降（忽略 jitter 上界）', () => {
    const a0 = computeReconnectDelay(0, 1_000, 60_000)
    const a3 = computeReconnectDelay(3, 1_000, 60_000)
    expect(a3).toBeGreaterThan(a0)
    expect(a3).toBeLessThanOrEqual(60_000)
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

  it('同 songId 重复 bind 不换 src', () => {
    controller.loadSong(7, false)
    const audio = controller.ensureAudio()
    const src1 = audio.src
    const changed = controller.bindSong(7)
    expect(changed).toBe(false)
    expect(audio.src).toBe(src1)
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

  it('prepareFromUserGesture 设置 play intent 且不 pause', () => {
    controller.loadSong(1, false)
    controller.prepareFromUserGesture()
    expect(controller.hasPlayIntent()).toBe(true)
    expect(controller.getLoadedSongId()).toBe(1)
  })
})

describe('mode-aware commands', () => {
  afterEach(() => {
    vi.restoreAllMocks()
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
    expect(usePlaybackStore.getState().localPositionGuardUntilMs).not.toBeNull()
  })

  it('setMode 在 store 中切换 remote/local；reset 回到 local', () => {
    expect(usePlaybackStore.getState().mode).toBe('local')
    usePlaybackStore.getState().setMode('remote')
    expect(usePlaybackStore.getState().mode).toBe('remote')
    usePlaybackStore.getState().setMode('local')
    expect(usePlaybackStore.getState().mode).toBe('local')
    usePlaybackStore.getState().setMode('remote')
    usePlaybackStore.getState().reset()
    expect(usePlaybackStore.getState().mode).toBe('local')
  })
})

describe('session bootstrap', () => {
  afterEach(() => {
    vi.restoreAllMocks()
    localAudioController.dispose()
    usePlaybackStore.getState().reset()
  })

  it('成功 bootstrap 写入完整 queue/current/modes 并 mark ready', async () => {
    const snapshot = makeSnapshot({
      version: 9,
      queue_len: 2,
      queue_preview: ['A', 'B'],
      queue_index: 1,
      current_song: { song_id: 12, title: 'B', duration_seconds: 90 },
      playback_state: 'playing',
      repeat_mode: 'one',
      shuffle_enabled: true,
      position_seconds: 33,
    })

    const result = await bootstrapPlayerSession(async () => snapshot)
    expect(result).toEqual(snapshot)

    const state = usePlaybackStore.getState()
    expect(state.sessionPhase).toBe('ready')
    expect(state.sessionError).toBeNull()
    expect(state.snapshot.queue_len).toBe(2)
    expect(state.snapshot.queue_preview).toEqual(['A', 'B'])
    expect(state.snapshot.queue_index).toBe(1)
    expect(state.snapshot.current_song?.title).toBe('B')
    expect(state.snapshot.repeat_mode).toBe('one')
    expect(state.snapshot.shuffle_enabled).toBe(true)
  })

  it('空 session bootstrap 标记 ready 且 isEmpty', async () => {
    const empty = makeSnapshot({
      version: 2,
      queue_len: 0,
      queue_preview: [],
      current_song: null,
      playback_state: 'idle',
    })
    await bootstrapPlayerSession(async () => empty)
    const state = usePlaybackStore.getState()
    expect(state.sessionPhase).toBe('ready')
    expect(isEmptyPlayerSession(state.snapshot)).toBe(true)
    expect(resolveQueueEmptyMessage('ready', true)).toContain('队列为空')
  })

  it('bootstrap 失败写入 error；ready 后不再降级', async () => {
    const failed = await bootstrapPlayerSession(async () => {
      throw new Error('daemon offline')
    })
    expect(failed).toBeNull()
    expect(usePlaybackStore.getState().sessionPhase).toBe('error')
    expect(usePlaybackStore.getState().sessionError).toBe('daemon offline')

    applyHydratedSnapshot(
      makeSnapshot({
        version: 3,
        queue_len: 1,
        queue_preview: ['X'],
        current_song: { song_id: 1, title: 'X', duration_seconds: 10 },
      }),
    )
    expect(usePlaybackStore.getState().sessionPhase).toBe('ready')

    usePlaybackStore.getState().markSessionError('later poll failed')
    expect(usePlaybackStore.getState().sessionPhase).toBe('ready')
    expect(usePlaybackStore.getState().sessionError).toBeNull()
  })

  it('local 安静恢复：playing 快照不触发 autoplay / play intent', () => {
    usePlaybackStore.getState().setMode('local')
    const playSpy = vi.spyOn(HTMLAudioElement.prototype, 'play')
    playSpy.mockResolvedValue(undefined)

    applyHydratedSnapshot(
      makeSnapshot({
        version: 4,
        playback_state: 'playing',
        queue_len: 1,
        queue_preview: ['Quiet'],
        queue_index: 0,
        current_song: { song_id: 77, title: 'Quiet', duration_seconds: 120 },
        position_seconds: 18,
      }),
    )

    // bootstrap 路径不调用 commandPlay；load 计划 autoplay=false
    expect(shouldAutoplayOnSessionRestore()).toBe(false)
    expect(
      resolveLocalSongLoadPlan(
        null,
        77,
        localAudioController.hasPlayIntent(),
        localAudioController.isPlaying(),
      ),
    ).toEqual({ songId: 77, autoplay: false })

    localAudioController.loadSong(77, shouldAutoplayOnSessionRestore())
    expect(localAudioController.hasPlayIntent()).toBe(false)
    expect(playSpy).not.toHaveBeenCalled()
  })

  it('requestBootstrapRetry 递增 token 并回到 loading', () => {
    usePlaybackStore.getState().markSessionError('boom')
    expect(usePlaybackStore.getState().sessionPhase).toBe('error')
    const before = usePlaybackStore.getState().bootstrapRetryToken
    usePlaybackStore.getState().requestBootstrapRetry()
    expect(usePlaybackStore.getState().bootstrapRetryToken).toBe(before + 1)
    expect(usePlaybackStore.getState().sessionPhase).toBe('loading')
    expect(usePlaybackStore.getState().sessionError).toBeNull()
  })

  it('同步中文案与 loading 空态', () => {
    expect(resolveQueueEmptyMessage('loading', true)).toContain('同步')
    expect(resolveQueueEmptyMessage('error', true)).toBeNull()
    expect(resolveQueueEmptyMessage('ready', false)).toBeNull()
  })
})
