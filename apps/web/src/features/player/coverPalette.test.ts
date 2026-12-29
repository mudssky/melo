import { describe, expect, it } from 'vitest'
import {
  buildCoverPalette,
  extractDominantColorsFromPixels,
  fallbackCoverPalette,
} from './coverPalette'

describe('coverPalette 封面动态取色引擎', () => {
  it('能从像素数组准确提取高饱和主色与对比辅色', () => {
    // 构造 8 个蓝色像素 + 4 个粉紫像素 + 4 个纯白噪点
    const pixels = new Uint8ClampedArray(16 * 4)
    for (let i = 0; i < 8; i += 1) {
      pixels.set([48, 120, 235, 255], i * 4)
    }
    for (let i = 8; i < 12; i += 1) {
      pixels.set([218, 96, 178, 255], i * 4)
    }
    for (let i = 12; i < 16; i += 1) {
      pixels.set([252, 252, 252, 255], i * 4)
    }
    const [primary, secondary] = extractDominantColorsFromPixels(pixels)
    expect(primary[2]).toBeGreaterThan(200)
    expect(secondary[0]).toBeGreaterThan(180)
  })

  it('生成完整浅色柔光、深色沉浸渐变与三段频谱色', () => {
    const palette = buildCoverPalette([72, 134, 240], [186, 118, 238])
    expect(palette.lightBackground).toContain('radial-gradient')
    expect(palette.darkBackground).toContain('radial-gradient')
    expect(palette.spectrumLight).toHaveLength(3)
    expect(palette.spectrumDark).toHaveLength(3)

    const fallback = fallbackCoverPalette('赤伶')
    expect(fallback.accentLight).toMatch(/^rgb\(/)
  })
})
