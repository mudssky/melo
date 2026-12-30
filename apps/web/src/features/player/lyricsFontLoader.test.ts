import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as apiClient from '../../api/client'
import * as desktopBridge from '../../desktop/bridge'
import {
  buildLyricsFontStack,
  clearSystemFontAvailabilityCache,
  detectInstalledSystemFontPresets,
  ensureCustomLyricsFontLoaded,
  enumerateSystemFonts,
  invalidateCustomFontCache,
  SYSTEM_FONT_QUICK_PRESETS,
} from './lyricsFontLoader'

describe('lyricsFontLoader', () => {
  const originalFontFace = globalThis.FontFace
  const originalQueryLocalFonts = (
    window as unknown as { queryLocalFonts?: unknown }
  ).queryLocalFonts

  beforeEach(() => {
    vi.restoreAllMocks()
    invalidateCustomFontCache(101)
    invalidateCustomFontCache(102)
  })

  afterEach(() => {
    globalThis.FontFace = originalFontFace
    ;(window as unknown as { queryLocalFonts?: unknown }).queryLocalFonts =
      originalQueryLocalFonts
  })

  it('构建安全的歌词字体回退栈并清洗特殊字符', () => {
    expect(buildLyricsFontStack(null)).toBeUndefined()
    expect(buildLyricsFontStack('   ')).toBeUndefined()
    expect(buildLyricsFontStack('LXGW WenKai')).toBe(
      '"LXGW WenKai", var(--font-sans)',
    )
    expect(buildLyricsFontStack('Noto Serif SC; color:red')).not.toContain(';')
    expect(buildLyricsFontStack('My "Quote" Font')).toContain('\\"Quote\\"')
  })

  it('通过鉴权拉取自定义字体并支持主文档与 PiP 跨文档注册及缓存失效', async () => {
    const fakeBytes = new Uint8Array([0x77, 0x4f, 0x46, 0x32, 1, 2, 3]).buffer
    const fetchSpy = vi
      .spyOn(apiClient, 'fetchCustomFontBinary')
      .mockResolvedValue(fakeBytes)

    const loadedFamilies: string[] = []
    class MockFontFace {
      family: string
      constructor(family: string, _source: ArrayBuffer) {
        this.family = family
      }
      async load() {
        loadedFamilies.push(this.family)
        return this
      }
    }
    globalThis.FontFace = MockFontFace as unknown as typeof FontFace

    const docAFonts = new Set<unknown>()
    const docA = {
      fonts: { add: (face: unknown) => docAFonts.add(face) },
    } as unknown as Document
    const docBFonts = new Set<unknown>()
    const docB = {
      fonts: { add: (face: unknown) => docBFonts.add(face) },
    } as unknown as Document

    // 首次并发调用共享同一注册任务，只拉取一次字节并注册一次 FontFace
    const [ok1, ok1Concurrent] = await Promise.all([
      ensureCustomLyricsFontLoaded(101, 'MeloCustomFont-abc', docA),
      ensureCustomLyricsFontLoaded(101, 'MeloCustomFont-abc', docA),
    ])
    expect(ok1).toBe(true)
    expect(ok1Concurrent).toBe(true)
    expect(fetchSpy).toHaveBeenCalledTimes(1)
    expect(docAFonts.size).toBe(1)

    // 同一文档重复调用幂等，不重复拉取也不重复注册
    const ok2 = await ensureCustomLyricsFontLoaded(
      101,
      'MeloCustomFont-abc',
      docA,
    )
    expect(ok2).toBe(true)
    expect(fetchSpy).toHaveBeenCalledTimes(1)
    expect(docAFonts.size).toBe(1)

    // 跨文档（如 Document PiP）复用已缓存字节，零额外网络请求
    const ok3 = await ensureCustomLyricsFontLoaded(
      101,
      'MeloCustomFont-abc',
      docB,
    )
    expect(ok3).toBe(true)
    expect(fetchSpy).toHaveBeenCalledTimes(1)
    expect(docBFonts.size).toBe(1)

    // 缓存失效后再次加载会重新拉取
    invalidateCustomFontCache(101)
    const docCFonts = new Set<unknown>()
    const docC = {
      fonts: { add: (face: unknown) => docCFonts.add(face) },
    } as unknown as Document
    const ok4 = await ensureCustomLyricsFontLoaded(
      101,
      'MeloCustomFont-abc',
      docC,
    )
    expect(ok4).toBe(true)
    expect(fetchSpy).toHaveBeenCalledTimes(2)
    expect(loadedFamilies).toHaveLength(3)
  })

  it('优先使用 Tauri 系统字体枚举，否则回退 Chromium Local Font Access API', async () => {
    vi.spyOn(apiClient, 'isTauriDesktop').mockReturnValue(true)
    vi.spyOn(desktopBridge, 'listDesktopSystemFonts').mockResolvedValue([
      'PingFang SC',
      'LXGW WenKai',
      'PingFang SC',
    ])
    const tauriRes = await enumerateSystemFonts()
    expect(tauriRes).toEqual(['LXGW WenKai', 'PingFang SC'])

    vi.spyOn(apiClient, 'isTauriDesktop').mockReturnValue(false)
    ;(window as unknown as { queryLocalFonts?: unknown }).queryLocalFonts = vi
      .fn()
      .mockResolvedValue([
        { family: 'Songti SC' },
        { family: 'Kaiti SC' },
        { family: 'Songti SC' },
      ])
    const browserRes = await enumerateSystemFonts()
    expect(browserRes).toEqual(['Kaiti SC', 'Songti SC'])

    ;(window as unknown as { queryLocalFonts?: unknown }).queryLocalFonts =
      undefined
    const fallbackRes = await enumerateSystemFonts()
    expect(fallbackRes).toBeNull()
  })

  it('仅展示本机实际已安装的系统字体预设，并按展示名去重', () => {
    clearSystemFontAvailabilityCache()

    // 1. 传入权威本机字体清单（模拟 Windows 机器仅装了楷体/宋体/微软雅黑）
    const winPresets = detectInstalledSystemFontPresets(
      SYSTEM_FONT_QUICK_PRESETS,
      ['Microsoft YaHei', 'KaiTi', 'SimSun', 'Arial'],
    )
    expect(winPresets.map((p) => p.family)).toEqual([
      'KaiTi',
      'SimSun',
      'Microsoft YaHei',
    ])

    // 2. 同名「思源宋体」同时命中两个底层 family 时自动去重只展示一次
    const linuxPresets = detectInstalledSystemFontPresets(
      SYSTEM_FONT_QUICK_PRESETS,
      ['Noto Serif CJK SC', 'Source Han Serif SC'],
    )
    expect(linuxPresets).toHaveLength(1)
    expect(linuxPresets[0]?.label).toBe('思源宋体')

    // 3. 离屏 Canvas 字形像素探测：未安装的 PingFang SC 与基线像素一致会被过滤，KaiTi 像素不同则保留
    let currentFont = ''
    const mockCtx = {
      fillStyle: '#000',
      textBaseline: 'alphabetic',
      get font() {
        return currentFont
      },
      set font(val: string) {
        currentFont = val
      },
      clearRect: vi.fn(),
      fillText: vi.fn(),
      getImageData: (_x: number, _y: number, w: number, h: number) => {
        const data = new Uint8ClampedArray(w * h * 4)
        // 为不同字形填入不同 alpha 指纹：KaiTi 独有，其余未安装字体回退到基线
        const seed = currentFont.includes('"KaiTi"')
          ? 200
          : currentFont.includes('serif') && !currentFont.includes('sans-serif')
            ? 120
            : currentFont.includes('monospace')
              ? 80
              : 50
        for (let i = 0; i < 40; i += 1) {
          data[i * 4 + 3] = seed
        }
        return { data }
      },
    }
    vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(
      mockCtx as unknown as CanvasRenderingContext2D,
    )

    const canvasDetected = detectInstalledSystemFontPresets([
      { family: 'PingFang SC', label: '苹方', hint: '' },
      { family: 'KaiTi', label: '楷体', hint: '' },
    ])
    expect(canvasDetected.map((p) => p.family)).toEqual(['KaiTi'])
  })
})
