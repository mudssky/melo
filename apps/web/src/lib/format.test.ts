import { describe, expect, it } from 'vitest'
import {
  clamp,
  coverFallbackGradient,
  formatBytes,
  formatDuration,
  getErrorMessage,
  readImageFileAsDataUrl,
} from './format'

describe('lib/format shared helpers', () => {
  it('clamps numeric values within bounds', () => {
    expect(clamp(5, 0, 10)).toBe(5)
    expect(clamp(-3, 0, 10)).toBe(0)
    expect(clamp(42, 0, 10)).toBe(10)
  })

  it('formats durations and byte sizes across ranges', () => {
    expect(formatDuration(null)).toBe('--:--')
    expect(formatDuration(125)).toBe('02:05')

    expect(formatBytes(null, { emptyLabel: '—' })).toBe('—')
    expect(formatBytes(512)).toBe('512 B')
    expect(formatBytes(2048, { kbDecimals: 0 })).toBe('2 KB')
    expect(formatBytes(1536)).toBe('1.5 KB')
    expect(formatBytes(3 * 1024 * 1024)).toBe('3.0 MB')
    expect(formatBytes(2.5 * 1024 * 1024 * 1024)).toBe('2.50 GB')
  })

  it('extracts readable error messages and validates image size limits', async () => {
    expect(getErrorMessage(new Error('network down'))).toBe('network down')
    expect(getErrorMessage('timeout')).toBe('timeout')
    expect(getErrorMessage('', 'fallback')).toBe('fallback')
    expect(coverFallbackGradient('Melo')).toContain('linear-gradient')

    const hugeFile = new File([new Uint8Array(1024)], 'big.png', {
      type: 'image/png',
    })
    await expect(readImageFileAsDataUrl(hugeFile, 128)).rejects.toThrow(
      '封面图片体积不能超过',
    )
  })
})
