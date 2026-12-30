import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  createPlaybackAudioContext,
  ensureAnalyserBinding,
  isHeavyScrollActive,
  notifyHeavyScrollActivity,
  registerAudioElementForSpectrum,
  resetAudioAnalyserForTest,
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

describe('audioAnalyser macOS 纯净直出保护与滚动礼让', () => {
  afterEach(() => {
    resetAudioAnalyserForTest()
    vi.restoreAllMocks()
  })

  it('skips Web Audio hijacking completely on macOS browsers to avoid CoreAudio crackling', () => {
    const ctorSpy = vi.fn()
    class MockMacAudioContext {
      constructor() {
        ctorSpy()
      }
    }
    vi.stubGlobal('AudioContext', MockMacAudioContext)
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('MacIntel')

    const fakeAudio = {
      readyState: 4,
      currentSrc: 'http://localhost/stream/1',
    } as unknown as HTMLAudioElement

    registerAudioElementForSpectrum(fakeAudio, () => 0)
    expect(ensureAnalyserBinding()).toBeNull()
    expect(ctorSpy).not.toHaveBeenCalled()
  })

  it('binds MediaElementAudioSourceNode with 25ms GainNode fade-in on non-macOS browsers', () => {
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

    class MockWinAudioContext {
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

    vi.stubGlobal('AudioContext', MockWinAudioContext)
    vi.spyOn(window.navigator, 'platform', 'get').mockReturnValue('Win32')
    vi.spyOn(window.navigator, 'userAgent', 'get').mockReturnValue(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64)',
    )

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
