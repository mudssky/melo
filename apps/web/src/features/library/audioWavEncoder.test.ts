import { describe, expect, it } from 'vitest'
import {
  computeRmsLevel,
  concatFloat32Chunks,
  downsampleMonoPcm,
  encodePcm16WavBytes,
} from './audioWavEncoder'

describe('audioWavEncoder', () => {
  it('downsamples 44100 Hz PCM to 11025 Hz with expected length', () => {
    const src = new Float32Array(44_100).fill(0.5)
    const dst = downsampleMonoPcm(src, 44_100, 11_025)
    expect(dst.length).toBe(11_025)
    expect(dst[0]).toBeCloseTo(0.5, 4)
  })

  it('encodes valid RIFF/WAVE 16-bit mono PCM header and samples', () => {
    const pcm = new Float32Array([0, 0.5, -0.5, 1.0, -1.0])
    const bytes = encodePcm16WavBytes(pcm, 11_025)
    expect(bytes.byteLength).toBe(44 + pcm.length * 2)

    const view = new DataView(bytes.buffer)
    const decoder = new TextDecoder('ascii')
    expect(decoder.decode(bytes.subarray(0, 4))).toBe('RIFF')
    expect(decoder.decode(bytes.subarray(8, 12))).toBe('WAVE')
    expect(view.getUint16(20, true)).toBe(1) // PCM
    expect(view.getUint16(22, true)).toBe(1) // Mono
    expect(view.getUint32(24, true)).toBe(11_025)
    expect(view.getUint16(34, true)).toBe(16)
    expect(view.getInt16(44, true)).toBe(0)
    expect(view.getInt16(46, true)).toBe(16384)
    expect(view.getInt16(48, true)).toBe(-16384)
  })

  it('concatenates chunks and computes bounded RMS level', () => {
    const merged = concatFloat32Chunks([
      new Float32Array([0.2, -0.2]),
      new Float32Array([0.2, -0.2]),
    ])
    expect(merged.length).toBe(4)
    const level = computeRmsLevel(merged)
    expect(level).toBeGreaterThan(0.5)
    expect(level).toBeLessThanOrEqual(1)
  })
})
