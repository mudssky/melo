import { describe, expect, it } from 'vitest'
import { mapLogFrequencyBands } from './audioAnalyser'
import {
  buildCoverPalette,
  extractDominantColorsFromPixels,
  fallbackCoverPalette,
} from './coverPalette'

describe('coverPalette 封面动态取色与多锚点和谐极光', () => {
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

  it('纯蓝封面也会在右上角合成和谐柔粉光晕，并压暗输出深宝石彩胶色阶', () => {
    const palette = buildCoverPalette([52, 112, 232], [58, 120, 238])
    expect(palette.lightBackground).toContain('radial-gradient(ellipse')
    expect(palette.darkBackground).toContain('radial-gradient(ellipse')
    expect(palette.spectrumLight).toHaveLength(3)
    expect(palette.spectrumDark).toHaveLength(3)
    expect(palette.vinylDisc).toHaveLength(3)

    // 验证右上角和谐补色在纯蓝主色下落在偏粉/暮紫色区（红通道显著高于绿通道）
    const rgbMatch = palette.harmonyGlowLight.match(
      /^rgb\((\d+),\s*(\d+),\s*(\d+)\)$/,
    )
    expect(rgbMatch).not.toBeNull()
    const r = Number(rgbMatch?.[1] ?? 0)
    const g = Number(rgbMatch?.[2] ?? 0)
    expect(r).toBeGreaterThan(g + 25)

    const fallback = fallbackCoverPalette('赤伶')
    expect(fallback.accentLight).toMatch(/^rgb\(/)
  })

  it('对数频带映射能把低音、中频与高频独立分散到不同波峰区间', () => {
    const fft = new Uint8Array(256)
    // 分别在低频(bin 3..5)、人声中频(bin 34..38)、高频泛音(bin 132..137)注入三个独立音乐窄带峰
    for (let b = 3; b <= 5; b += 1) fft[b] = 220
    for (let b = 34; b <= 38; b += 1) fft[b] = 210
    for (let b = 132; b <= 137; b += 1) fft[b] = 200
    const { bands, framePeak } = mapLogFrequencyBands(fft, 48, 0.8)
    expect(framePeak).toBeGreaterThan(0.5)

    const leftMax = Math.max(...Array.from(bands.slice(0, 12)))
    const midMax = Math.max(...Array.from(bands.slice(14, 30)))
    const rightMax = Math.max(...Array.from(bands.slice(32, 48)))
    expect(leftMax).toBeGreaterThan(0.4)
    expect(midMax).toBeGreaterThan(0.4)
    expect(rightMax).toBeGreaterThan(0.4)
  })
})
