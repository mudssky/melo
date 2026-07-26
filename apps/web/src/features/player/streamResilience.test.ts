import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  isHttpStatusRetryable,
  isMediaErrorRetryable,
  LocalAudioController,
  probeStreamStatus,
  STREAM_RETRY_DELAYS_MS,
  streamFailureKindFromStatus,
} from '@/features/player/localAudio'

describe('stream resilience helpers', () => {
  it('401/403/404 不重试；5xx 可重试', () => {
    expect(isHttpStatusRetryable(401)).toBe(false)
    expect(isHttpStatusRetryable(403)).toBe(false)
    expect(isHttpStatusRetryable(404)).toBe(false)
    expect(isHttpStatusRetryable(500)).toBe(true)
    expect(isHttpStatusRetryable(0)).toBe(true)
    expect(streamFailureKindFromStatus(401)).toBe('auth')
    expect(streamFailureKindFromStatus(404)).toBe('not_found')
    expect(streamFailureKindFromStatus(503)).toBe('retryable')
  })

  it('MediaError 网络/解码可重试', () => {
    expect(isMediaErrorRetryable(2)).toBe(true)
    expect(isMediaErrorRetryable(3)).toBe(true)
    expect(isMediaErrorRetryable(4)).toBe(false)
  })

  it('probeStreamStatus 返回 status；网络失败为 0', async () => {
    const ok = await probeStreamStatus('http://x/stream', (async () => ({
      status: 206,
    })) as unknown as typeof fetch)
    expect(ok).toBe(206)

    const fail = await probeStreamStatus('http://x/stream', (async () => {
      throw new Error('offline')
    }) as unknown as typeof fetch)
    expect(fail).toBe(0)
  })

  it('退避表为 200/1000/3000', () => {
    expect([...STREAM_RETRY_DELAYS_MS]).toEqual([200, 1000, 3000])
  })
})

/**
 * 刷新微任务队列。
 *
 * @returns Promise
 */
async function flushMicrotasks(): Promise<void> {
  await Promise.resolve()
  await Promise.resolve()
  await Promise.resolve()
}

describe('LocalAudioController stream retry', () => {
  let controller: LocalAudioController

  beforeEach(() => {
    controller = new LocalAudioController()
  })

  afterEach(() => {
    controller.dispose()
    vi.unstubAllGlobals()
    vi.restoreAllMocks()
    vi.useRealTimers()
  })

  it('media error 可重试时进入 retrying 并抬高 attempt', async () => {
    vi.useFakeTimers()
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({ status: 503 })),
    )

    const audio = controller.ensureAudio()
    controller.loadSong(9, false)
    expect(controller.getStreamPhase()).toBe('loading')

    // 解除 bindSong 的 ignore 窗口
    await vi.advanceTimersByTimeAsync(1)
    await flushMicrotasks()

    Object.defineProperty(audio, 'error', {
      configurable: true,
      get: () => ({ code: 2 }),
    })
    audio.dispatchEvent(new Event('error'))
    await flushMicrotasks()
    // probe 是 async；再推一次
    await vi.advanceTimersByTimeAsync(0)
    await flushMicrotasks()

    expect(controller.getStreamPhase()).toBe('retrying')
    expect(controller.getStreamAttempt()).toBe(1)
    expect(controller.getLastPlayError() ?? '').toMatch(/重试/)

    await vi.advanceTimersByTimeAsync(200)
    await flushMicrotasks()
    expect(controller.getLoadedSongId()).toBe(9)
  })

  it('401 探测后不重试，直接 failed', async () => {
    vi.useFakeTimers()
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => ({ status: 401 })),
    )
    const audio = controller.ensureAudio()
    controller.loadSong(3, false)
    await vi.advanceTimersByTimeAsync(1)
    await flushMicrotasks()

    Object.defineProperty(audio, 'error', {
      configurable: true,
      get: () => ({ code: 2 }),
    })
    audio.dispatchEvent(new Event('error'))
    await flushMicrotasks()
    await vi.advanceTimersByTimeAsync(0)
    await flushMicrotasks()

    expect(controller.getStreamPhase()).toBe('failed')
    expect(controller.getStreamAttempt()).toBe(0)
    expect(controller.getLastPlayError() ?? '').toMatch(/鉴权|401/)
  })

  it('retryLoad 重置 attempt 并进入 loading', () => {
    const audio = controller.ensureAudio()
    controller.loadSong(5, false)
    controller.retryLoad()
    expect(controller.getStreamAttempt()).toBe(0)
    expect(controller.getStreamPhase()).toBe('loading')
    expect(audio.src).toContain('/stream')
  })
})
