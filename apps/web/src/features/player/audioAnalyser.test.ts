import { afterEach, describe, expect, it, vi } from 'vitest'
import type { DesktopSpectrumFrame } from '../../desktop/bridge'
import {
  acquireSpectrumSource,
  createPlaybackAudioContext,
  ensureAnalyserBinding,
  getNativeSpectrumDebugStateForTest,
  isHeavyScrollActive,
  notifyHeavyScrollActivity,
  registerAudioElementForSpectrum,
  resetAudioAnalyserForTest,
  resolveSpectrumSourceKind,
  setNativeSpectrumTransportForTest,
} from './audioAnalyser'

describe('audioAnalyser createPlaybackAudioContext', () => {
  it('passes latencyHint: playback to AudioContext constructor for stable macOS CoreAudio buffering', () => {
    const receivedOptions: unknown[] = []
    class MockAudioContext {
      constructor(options?: AudioContextOptions) {
        receivedOptions.push(options)
      }
    }

    const ctx = createPlaybackAudioContext(
      MockAudioContext as unknown as typeof AudioContext,
    )
    expect(ctx).toBeInstanceOf(MockAudioContext)
    expect(receivedOptions).toEqual([{ latencyHint: 'playback' }])
  })

  it('falls back to zero-arg AudioContext constructor if options are unsupported', () => {
    const ctorSpy = vi.fn()
    class LegacyAudioContext {
      constructor(options?: AudioContextOptions) {
        ctorSpy(options)
        if (options !== undefined) {
          throw new TypeError('AudioContextOptions not supported')
        }
      }
    }

    const ctx = createPlaybackAudioContext(
      LegacyAudioContext as unknown as typeof AudioContext,
    )
    expect(ctx).toBeInstanceOf(LegacyAudioContext)
    expect(ctorSpy).toHaveBeenCalledTimes(2)
    expect(ctorSpy).toHaveBeenNthCalledWith(1, { latencyHint: 'playback' })
    expect(ctorSpy).toHaveBeenNthCalledWith(2, undefined)
  })
})

describe('audioAnalyser 真实 FFT 频谱绑定与滚动礼让', () => {
  afterEach(() => {
    resetAudioAnalyserForTest()
    vi.restoreAllMocks()
  })

  it('binds MediaElementAudioSourceNode with latencyHint playback and 25ms GainNode fade-in across platforms including macOS', () => {
    const setValueAtTime = vi.fn()
    const linearRampToValueAtTime = vi.fn()
    const gainConnect = vi.fn()
    const analyserConnect = vi.fn()
    const sourceConnect = vi.fn()

    const gainNode = {
      gain: { setValueAtTime, linearRampToValueAtTime },
      connect: gainConnect,
    }
    const analyser = {
      fftSize: 0,
      smoothingTimeConstant: 0,
      frequencyBinCount: 256,
      connect: analyserConnect,
      disconnect: vi.fn(),
    }

    class MockDesktopAudioContext {
      state = 'running'
      currentTime = 1.5
      destination = { id: 'dest' }
      createMediaElementSource = vi.fn(() => ({
        connect: sourceConnect,
        disconnect: vi.fn(),
      }))
      createAnalyser = () => analyser
      createGain = () => gainNode
      resume = vi.fn().mockResolvedValue(undefined)
      close = vi.fn().mockResolvedValue(undefined)
    }

    vi.stubGlobal('AudioContext', MockDesktopAudioContext)
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('MacIntel')

    const fakeAudio = {
      readyState: 4,
      currentSrc: 'http://localhost/stream/1',
    } as unknown as HTMLAudioElement

    registerAudioElementForSpectrum(fakeAudio, () => 0)
    const active = ensureAnalyserBinding()

    expect(active).not.toBeNull()
    expect(sourceConnect).toHaveBeenCalledWith(analyser)
    expect(analyserConnect).toHaveBeenCalledWith(gainNode)
    expect(gainConnect).toHaveBeenCalledWith({ id: 'dest' })
    expect(setValueAtTime).toHaveBeenCalledWith(0.001, 1.5)
    expect(linearRampToValueAtTime).toHaveBeenCalledWith(1, 1.525)
  })

  it('tracks scroll yield window accurately without React re-renders', () => {
    const nowSpy = vi.spyOn(performance, 'now')
    nowSpy.mockReturnValue(1000)
    notifyHeavyScrollActivity(180)
    expect(isHeavyScrollActive(1050)).toBe(true)
    expect(isHeavyScrollActive(1179)).toBe(true)
    expect(isHeavyScrollActive(1180)).toBe(false)
  })
})

function setMockVisibilityState(state: DocumentVisibilityState): void {
  Object.defineProperty(document, 'visibilityState', {
    configurable: true,
    value: state,
  })
  document.dispatchEvent(new Event('visibilitychange'))
}

describe('SpectrumSource 统一频谱源与可见性门控', () => {
  afterEach(() => {
    setMockVisibilityState('visible')
    resetAudioAnalyserForTest()
    vi.restoreAllMocks()
  })

  it('resolves source kind accurately across desktop-native, browser, and remote-daemon modes', () => {
    expect(resolveSpectrumSourceKind('desktop-native', true)).toBe(
      'tauri-native',
    )
    expect(resolveSpectrumSourceKind('desktop-native', false)).toBe('fallback')
    expect(resolveSpectrumSourceKind('browser', true)).toBe('web-audio')
    expect(resolveSpectrumSourceKind('browser', false)).toBe('web-audio')
    expect(resolveSpectrumSourceKind('remote-daemon', true)).toBe('fallback')
    expect(resolveSpectrumSourceKind('remote-daemon', false)).toBe('fallback')
  })

  it('streams native FFT frames without creating Web AudioContext, interpolates bars, and cleans up on mode switch', async () => {
    const capture: {
      emitFrame: ((frame: DesktopSpectrumFrame) => void) | null
    } = { emitFrame: null }
    const unsubscribeSpy = vi.fn()
    const subscribeSpy = vi.fn(
      async (onFrame: (frame: DesktopSpectrumFrame) => void) => {
        capture.emitFrame = onFrame
        return unsubscribeSpy
      },
    )
    const setActiveSpy = vi.fn().mockResolvedValue(undefined)
    const audioCtxSpy = vi.fn()
    vi.stubGlobal('AudioContext', audioCtxSpy)

    setNativeSpectrumTransportForTest({
      isAvailable: () => true,
      subscribe: subscribeSpy,
      setActive: setActiveSpy,
    })

    const nativeSource = acquireSpectrumSource('desktop-native')
    expect(nativeSource.kind).toBe('tauri-native')
    await Promise.resolve()

    expect(subscribeSpy).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest()).toEqual({
      consumerCount: 1,
      subscribed: true,
      pendingSubscribe: false,
    })

    const bars = Array.from({ length: 64 }, (_, i) => (i === 16 ? 0.9 : 0.05))
    capture.emitFrame?.({
      bars,
      rms_left: 0.42,
      rms_right: 0.38,
      peak_db: -4.5,
      bass_energy: 0.65,
      is_playing: true,
    })

    const target = new Float32Array(96)
    nativeSource.sample(target, true, 100)
    // 索引 16/63 映射到 96 柱约 24 号柱，应出现明显峰值且绝不创建 Web AudioContext
    expect(target[24]).toBeGreaterThan(0.4)
    expect(target[0]).toBeLessThan(0.1)
    expect(audioCtxSpy).not.toHaveBeenCalled()
    expect(nativeSource.getMetrics()).toEqual({
      rmsLeft: 0.42,
      rmsRight: 0.38,
      peakDb: -4.5,
      bassEnergy: 0.65,
    })

    // 暂停后平滑衰减
    const beforePause = target[24] ?? 0
    nativeSource.sample(target, false, 120)
    expect(target[24]).toBeLessThan(beforePause)

    // 切换出声模式（先销毁原生源，再获取 browser / remote-daemon 源）
    nativeSource.dispose()
    expect(unsubscribeSpy).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest().consumerCount).toBe(0)

    const remoteSource = acquireSpectrumSource('remote-daemon')
    expect(remoteSource.kind).toBe('fallback')
    expect(subscribeSpy).toHaveBeenCalledTimes(1)
    const fallbackBins = new Float32Array(32)
    remoteSource.sample(fallbackBins, true, 500)
    expect(Array.from(fallbackBins).some((v) => v > 0)).toBe(true)
    remoteSource.dispose()
  })

  it('pauses and resumes native Tauri channel subscription on document.visibilityState changes', async () => {
    const unsubFns: Array<ReturnType<typeof vi.fn>> = []
    const subscribeSpy = vi.fn(async () => {
      const fn = vi.fn()
      unsubFns.push(fn)
      return fn
    })
    const setActiveSpy = vi.fn().mockResolvedValue(undefined)

    setNativeSpectrumTransportForTest({
      isAvailable: () => true,
      subscribe: subscribeSpy,
      setActive: setActiveSpy,
    })

    // 页面初始处于隐藏态：挂载消费者也不应建立 Tauri Channel
    setMockVisibilityState('hidden')
    const source = acquireSpectrumSource('desktop-native')
    await Promise.resolve()
    expect(subscribeSpy).not.toHaveBeenCalled()

    // 页面恢复可见：立即建立订阅
    setMockVisibilityState('visible')
    await Promise.resolve()
    expect(subscribeSpy).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest().subscribed).toBe(true)

    // 窗口再次隐藏/最小化：立即退订停止推帧
    setMockVisibilityState('hidden')
    expect(unsubFns[0]).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest().subscribed).toBe(false)

    // 再次恢复可见：重新建立订阅
    setMockVisibilityState('visible')
    await Promise.resolve()
    expect(subscribeSpy).toHaveBeenCalledTimes(2)

    // 卸载清理（幂等 dispose）
    source.dispose()
    source.dispose()
    expect(unsubFns[1]).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest()).toEqual({
      consumerCount: 0,
      subscribed: false,
      pendingSubscribe: false,
    })
  })

  it('shares a single native channel across multiple consumers and cleans up late-resolving subscribes on unmount', async () => {
    const deferred: { resolve: ((unsub: () => void) => void) | null } = {
      resolve: null,
    }
    const lateUnsubSpy = vi.fn()
    const subscribeSpy = vi.fn(
      () =>
        new Promise<() => void>((resolve) => {
          deferred.resolve = resolve
        }),
    )
    const setActiveSpy = vi.fn().mockResolvedValue(undefined)

    setNativeSpectrumTransportForTest({
      isAvailable: () => true,
      subscribe: subscribeSpy,
      setActive: setActiveSpy,
    })

    const first = acquireSpectrumSource('desktop-native')
    const second = acquireSpectrumSource('desktop-native')
    expect(subscribeSpy).toHaveBeenCalledTimes(1)
    expect(getNativeSpectrumDebugStateForTest().consumerCount).toBe(2)

    // 第一个卸载不应中断第二个消费者的共享订阅
    first.dispose()
    expect(getNativeSpectrumDebugStateForTest().consumerCount).toBe(1)
    expect(setActiveSpy).not.toHaveBeenCalled()

    // 第二个在 subscribe 尚未 resolve 前卸载：应立即通知 setActive(false)，且迟到的 resolve 立即退订
    second.dispose()
    expect(getNativeSpectrumDebugStateForTest().consumerCount).toBe(0)
    expect(setActiveSpy).toHaveBeenCalledWith(false)

    deferred.resolve?.(lateUnsubSpy)
    await Promise.resolve()
    expect(lateUnsubSpy).toHaveBeenCalledTimes(1)
  })
})
