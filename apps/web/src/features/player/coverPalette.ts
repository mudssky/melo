export type RgbTuple = [number, number, number]

/** 从歌曲封面提取并校正后的播放页动态配色方案。 */
export interface CoverPalette {
  /** 主色调 RGB。 */
  primary: RgbTuple
  /** 辅助色调 RGB。 */
  secondary: RgbTuple
  /** 浅色柔光封面背景 CSS 渐变（默认基调，清透柔和）。 */
  lightBackground: string
  /** 深色沉浸封面背景 CSS 渐变。 */
  darkBackground: string
  /** 浅色背景上的高亮歌词与按钮强调色。 */
  accentLight: string
  /** 深色背景上的高亮歌词与按钮强调色。 */
  accentDark: string
  /** 浅色背景上的选中态/高亮柔底色。 */
  accentSoftLight: string
  /** 深色背景上的选中态/高亮柔底色。 */
  accentSoftDark: string
  /** 频谱 Canvas 三段柔和渐变色（浅色背景用，首色与 accentLight 同源）。 */
  spectrumLight: [string, string, string]
  /** 频谱 Canvas 三段柔和渐变色（深色背景用，首色与 accentDark 同源）。 */
  spectrumDark: [string, string, string]
  /** 深色高质感彩胶盘三阶色（从封面主色压暗计算，保证任何浅色封面下圆盘都偏深沉有光泽、绝不发白）。 */
  vinylDisc: [string, string, string]
}

const paletteCache = new Map<string, CoverPalette>()

function clampByte(v: number): number {
  return Math.max(0, Math.min(255, Math.round(v)))
}

function rgbToHsl([r, g, b]: RgbTuple): [number, number, number] {
  const rn = r / 255
  const gn = g / 255
  const bn = b / 255
  const max = Math.max(rn, gn, bn)
  const min = Math.min(rn, gn, bn)
  const l = (max + min) / 2
  if (max === min) return [0, 0, l]
  const d = max - min
  const s = l > 0.5 ? d / (2 - max - min) : d / (max + min)
  let h = 0
  if (max === rn) h = (gn - bn) / d + (gn < bn ? 6 : 0)
  else if (max === gn) h = (bn - rn) / d + 2
  else h = (rn - gn) / d + 4
  return [h * 60, s, l]
}

function hslToRgb(h: number, s: number, l: number): RgbTuple {
  const hn = (((h % 360) + 360) % 360) / 360
  if (s <= 0) {
    const gray = clampByte(l * 255)
    return [gray, gray, gray]
  }
  const q = l < 0.5 ? l * (1 + s) : l + s - l * s
  const p = 2 * l - q
  const hue2rgb = (tRaw: number): number => {
    let t = tRaw
    if (t < 0) t += 1
    if (t > 1) t -= 1
    if (t < 1 / 6) return p + (q - p) * 6 * t
    if (t < 1 / 2) return q
    if (t < 2 / 3) return p + (q - p) * (2 / 3 - t) * 6
    return p
  }
  return [
    clampByte(hue2rgb(hn + 1 / 3) * 255),
    clampByte(hue2rgb(hn) * 255),
    clampByte(hue2rgb(hn - 1 / 3) * 255),
  ]
}

function rgba([r, g, b]: RgbTuple, alpha: number): string {
  return `rgba(${r}, ${g}, ${b}, ${alpha})`
}

function rgbStr([r, g, b]: RgbTuple): string {
  return `rgb(${r}, ${g}, ${b})`
}

/**
 * 由主/辅双色构造完整的浅色柔光 + 深色沉浸播放页配色方案（纯函数，可用于离线单测与无封面回退）。
 *
 * # 参数
 * - `primary`：提取的主色 RGB
 * - `secondary`：提取的辅色 RGB
 *
 * # 返回值
 * - `CoverPalette`：完整背景渐变、高亮强调色与频谱三段色
 */
export function buildCoverPalette(
  primary: RgbTuple,
  secondary: RgbTuple,
): CoverPalette {
  const [h1, s1] = rgbToHsl(primary)
  const [h2, s2] = rgbToHsl(secondary)

  // 校正饱和度，避免极灰封面缺乏氛围或过艳荧光色刺眼
  const sat1 = Math.max(0.28, Math.min(0.74, s1 || 0.42))
  const sat2 = Math.max(0.25, Math.min(0.7, s2 || 0.38))
  const hue2 = Math.abs(h1 - h2) < 18 ? (h1 + 38) % 360 : h2

  // 浅色柔光：极淡高明度通透底色 + 主辅双色轻柔光晕
  const lightBase1 = hslToRgb(h1, Math.min(0.42, sat1 * 0.6), 0.94)
  const lightBase2 = hslToRgb(hue2, Math.min(0.38, sat2 * 0.55), 0.96)
  const lightGlow1 = hslToRgb(h1, Math.min(0.68, sat1), 0.78)
  const lightGlow2 = hslToRgb(hue2, Math.min(0.64, sat2), 0.8)

  // 深色沉浸：暗房深邃底色 + 饱和流光
  const darkBase1 = hslToRgb(h1, Math.min(0.48, sat1 * 0.7), 0.12)
  const darkBase2 = hslToRgb(hue2, Math.min(0.4, sat2 * 0.6), 0.08)
  const darkGlow1 = hslToRgb(h1, Math.min(0.72, sat1), 0.42)
  const darkGlow2 = hslToRgb(hue2, Math.min(0.66, sat2), 0.36)

  const accentLightRgb = hslToRgb(h1, Math.max(0.56, sat1), 0.44)
  const accentDarkRgb = hslToRgb(h1, Math.max(0.66, sat1), 0.72)

  // 频谱首色与高亮歌词/播放按钮/进度圆点保持完全同源，次色取同色系相邻辅色，整体浑然一体
  const specL2 = hslToRgb(hue2, Math.max(0.54, sat2), 0.56)
  const specL3 = hslToRgb((h1 + hue2) / 2, Math.max(0.48, sat1), 0.66)

  const specD2 = hslToRgb(hue2, Math.max(0.62, sat2), 0.64)
  const specD3 = hslToRgb((h1 + hue2) / 2, Math.max(0.54, sat1), 0.78)

  // 彩胶圆盘固定压暗到深宝石色阶（L = 0.25..0.44），配合外层固定光源各向异性拉丝反光
  const vinylSat = Math.max(0.24, Math.min(0.46, sat1 * 0.72))
  const vinylDeep = hslToRgb(h1, vinylSat, 0.24)
  const vinylMid = hslToRgb(h1, vinylSat * 0.92, 0.36)
  const vinylRim = hslToRgb(hue2, Math.min(0.42, vinylSat * 0.85), 0.44)

  return {
    primary,
    secondary,
    lightBackground: [
      `radial-gradient(circle at 18% 22%, ${rgba(lightGlow1, 0.44)}, transparent 54%)`,
      `radial-gradient(circle at 82% 26%, ${rgba(lightGlow2, 0.4)}, transparent 52%)`,
      `radial-gradient(circle at 52% 88%, ${rgba(lightGlow1, 0.28)}, transparent 58%)`,
      `linear-gradient(145deg, ${rgbStr(lightBase1)} 0%, ${rgbStr(lightBase2)} 55%, #f5f7fb 100%)`,
    ].join(', '),
    darkBackground: [
      `radial-gradient(circle at 24% 30%, ${rgba(darkGlow1, 0.42)}, transparent 55%)`,
      `radial-gradient(circle at 78% 66%, ${rgba(darkGlow2, 0.36)}, transparent 54%)`,
      `linear-gradient(165deg, ${rgbStr(darkBase1)} 0%, ${rgbStr(darkBase2)} 62%, #111318 100%)`,
    ].join(', '),
    accentLight: rgbStr(accentLightRgb),
    accentDark: rgbStr(accentDarkRgb),
    accentSoftLight: rgba(accentLightRgb, 0.14),
    accentSoftDark: rgba(accentDarkRgb, 0.22),
    spectrumLight: [rgbStr(accentLightRgb), rgbStr(specL2), rgbStr(specL3)],
    spectrumDark: [rgbStr(accentDarkRgb), rgbStr(specD2), rgbStr(specD3)],
    vinylDisc: [rgbStr(vinylDeep), rgbStr(vinylMid), rgbStr(vinylRim)],
  }
}

/** 精选 6 组克制耐看的低饱和默认极光双色（避开哈希直算可能撞出的脏绿/土黄色）。 */
const CURATED_FALLBACK_PAIRS: readonly [RgbTuple, RgbTuple][] = [
  // 1. 晴空靛紫（类似参考图柔蓝紫气质）
  [
    [95, 107, 236],
    [136, 152, 245],
  ],
  // 2. 海盐薄荷青
  [
    [52, 158, 178],
    [96, 188, 182],
  ],
  // 3. 雾霭暮玫粉
  [
    [198, 104, 140],
    [166, 118, 206],
  ],
  // 4. 暖杏琥珀金
  [
    [210, 134, 86],
    [198, 160, 108],
  ],
  // 5. 鼠尾草森绿
  [
    [78, 156, 128],
    [98, 154, 178],
  ],
  // 6. 月白紫罗兰
  [
    [132, 108, 214],
    [102, 144, 224],
  ],
] as const

/**
 * 按曲目/专辑种子稳定映射到精选默认柔和色板（无封面或加载失败时使用，同一首歌始终保持一致）。
 *
 * # 参数
 * - `seed`：用于确定性映射的标识（优先专辑/艺人/曲名）
 *
 * # 返回值
 * - `CoverPalette`：完整动态色板
 */
export function fallbackCoverPalette(seed: string): CoverPalette {
  let hash = 0
  for (let i = 0; i < seed.length; i += 1) {
    hash = (hash * 31 + seed.charCodeAt(i)) >>> 0
  }
  const pair =
    CURATED_FALLBACK_PAIRS[hash % CURATED_FALLBACK_PAIRS.length] ??
    CURATED_FALLBACK_PAIRS[0]
  if (!pair) {
    return buildCoverPalette([95, 107, 236], [136, 152, 245])
  }
  return buildCoverPalette(pair[0], pair[1])
}

/**
 * 从 RGBA 像素数组提取最具代表性的主色与辅色（按色相桶加权聚类，忽略极暗/极白像素）。
 */
export function extractDominantColorsFromPixels(
  pixels: Uint8ClampedArray,
): [RgbTuple, RgbTuple] {
  const buckets = new Array<{
    weight: number
    r: number
    g: number
    b: number
  }>(12)
  for (let i = 0; i < 12; i += 1) {
    buckets[i] = { weight: 0, r: 0, g: 0, b: 0 }
  }

  let fallbackR = 0
  let fallbackG = 0
  let fallbackB = 0
  let fallbackCount = 0

  for (let i = 0; i < pixels.length; i += 4) {
    const a = pixels[i + 3] ?? 255
    if (a < 128) continue
    const r = pixels[i] ?? 0
    const g = pixels[i + 1] ?? 0
    const b = pixels[i + 2] ?? 0
    fallbackR += r
    fallbackG += g
    fallbackB += b
    fallbackCount += 1

    const [h, s, l] = rgbToHsl([r, g, b])
    if (l < 0.08 || l > 0.94 || s < 0.1) continue
    const bucketIdx = Math.floor((h % 360) / 30) % 12
    const weight = (0.35 + s * 1.4) * (1 - Math.abs(l - 0.5) * 0.7)
    const bucket = buckets[bucketIdx]
    if (bucket) {
      bucket.weight += weight
      bucket.r += r * weight
      bucket.g += g * weight
      bucket.b += b * weight
    }
  }

  const ranked = buckets
    .map((b, idx) => ({ ...b, idx }))
    .filter((b) => b.weight > 0)
    .sort((a, b) => b.weight - a.weight)

  const first = ranked[0]
  if (!first) {
    if (fallbackCount === 0)
      return [
        [88, 128, 224],
        [140, 112, 232],
      ]
    const avg: RgbTuple = [
      clampByte(fallbackR / fallbackCount),
      clampByte(fallbackG / fallbackCount),
      clampByte(fallbackB / fallbackCount),
    ]
    return [avg, avg]
  }
  const primary: RgbTuple = [
    clampByte(first.r / first.weight),
    clampByte(first.g / first.weight),
    clampByte(first.b / first.weight),
  ]

  // 寻找与主色色相拉开距离的次主色，形成丰富层次感
  const second =
    ranked.find((cand) => {
      const diff = Math.abs(cand.idx - first.idx)
      return Math.min(diff, 12 - diff) >= 2
    }) ?? ranked[1]

  const secondary: RgbTuple = second
    ? [
        clampByte(second.r / second.weight),
        clampByte(second.g / second.weight),
        clampByte(second.b / second.weight),
      ]
    : primary

  return [primary, secondary]
}

/**
 * 异步从歌曲封面 URL 提取动态配色方案（带内存缓存，零额外依赖）。
 *
 * # 参数
 * - `url`：封面图片地址
 * - `fallbackSeed`：无图或加载失败时的种子字符串（如曲目标题）
 *
 * # 返回值
 * - `Promise<CoverPalette>`：提取并校正后的播放页配色方案
 */
export async function extractCoverPalette(
  url: string,
  fallbackSeed: string,
): Promise<CoverPalette> {
  const cached = paletteCache.get(url)
  if (cached) return cached

  if (typeof document === 'undefined' || typeof Image === 'undefined') {
    return fallbackCoverPalette(fallbackSeed)
  }

  return new Promise((resolve) => {
    const img = new Image()
    img.crossOrigin = 'use-credentials'
    img.onload = () => {
      try {
        const size = 24
        const canvas = document.createElement('canvas')
        canvas.width = size
        canvas.height = size
        const ctx = canvas.getContext('2d', { willReadFrequently: true })
        if (!ctx) {
          resolve(fallbackCoverPalette(fallbackSeed))
          return
        }
        ctx.drawImage(img, 0, 0, size, size)
        const data = ctx.getImageData(0, 0, size, size).data
        const [primary, secondary] = extractDominantColorsFromPixels(data)
        const palette = buildCoverPalette(primary, secondary)
        paletteCache.set(url, palette)
        resolve(palette)
      } catch {
        resolve(fallbackCoverPalette(fallbackSeed))
      }
    }
    img.onerror = () => {
      resolve(fallbackCoverPalette(fallbackSeed))
    }
    img.src = url
  })
}
