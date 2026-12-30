import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import * as apiClient from '../../api/client'
import * as desktopBridge from '../../desktop/bridge'
import {
  buildLyricsFontStack,
  ensureCustomLyricsFontLoaded,
  enumerateSystemFonts,
  invalidateCustomFontCache,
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
})
