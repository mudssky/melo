import { describe, expect, it, vi } from 'vitest'
import { createPlaybackAudioContext } from './audioAnalyser'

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
