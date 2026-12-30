import { fetchCustomFontBinary, isTauriDesktop } from '../../api/client'
import { listDesktopSystemFonts } from '../../desktop/bridge'

/** 常见跨平台中文字体快捷推荐（供浏览器不支持 Local Font Access API 时一键点选）。 */
export interface SystemFontPreset {
  family: string
  label: string
  hint: string
}

export const SYSTEM_FONT_QUICK_PRESETS: readonly SystemFontPreset[] = [
  { family: 'LXGW WenKai', label: '霞鹜文楷', hint: '温润手写文楷' },
  { family: 'KaiTi', label: '楷体', hint: 'Windows 经典书卷楷体' },
  { family: 'Kaiti SC', label: '华文楷体', hint: 'macOS 温润书卷楷体' },
  { family: 'STKaiti', label: '华文楷体', hint: '经典书卷楷体' },
  { family: 'AR PL UKai CN', label: '文鼎楷体', hint: 'Linux 开源楷体' },
  { family: 'STXingkai', label: '华文行楷', hint: '潇洒手写行楷' },
  { family: 'SimSun', label: '宋体', hint: 'Windows 经典衬线宋体' },
  { family: 'Songti SC', label: '华文宋体', hint: 'macOS 古典衬线宋体' },
  { family: 'Noto Serif CJK SC', label: '思源宋体', hint: '人文衬线宋体' },
  { family: 'Source Han Serif SC', label: '思源宋体', hint: '人文衬线宋体' },
  { family: 'FangSong', label: '仿宋', hint: '清雅瘦长仿宋体' },
  { family: 'STFangsong', label: '华文仿宋', hint: '清雅瘦长仿宋体' },
  { family: 'Yuanti SC', label: '圆体', hint: '柔和圆润无衬线' },
  { family: 'YouYuan', label: '幼圆', hint: '轻快圆润字体' },
  { family: 'PingFang SC', label: '苹方', hint: 'macOS 现代无衬线' },
  { family: 'Microsoft YaHei', label: '微软雅黑', hint: 'Windows 清晰无衬线' },
  { family: 'Noto Sans CJK SC', label: '思源黑体', hint: '跨平台现代无衬线' },
] as const

const GENERIC_BASELINES = ['sans-serif', 'serif', 'monospace'] as const
const fontAvailabilityCache = new Map<string, boolean>()

function escapeCssFontFamily(family: string): string {
  return family.replace(/\\/g, '\\\\').replace(/"/g, '\\"')
}

function captureGlyphAlpha(
  ctx: CanvasRenderingContext2D,
  width: number,
  height: number,
  familySpec: string,
): Uint8Array {
  ctx.clearRect(0, 0, width, height)
  ctx.fillStyle = '#000'
  ctx.textBaseline = 'alphabetic'
  ctx.font = `32px ${familySpec}`
  ctx.fillText('永', 2, 34)
  ctx.font = `20px ${familySpec}`
  ctx.fillText('g', 34, 34)
  const data = ctx.getImageData(0, 0, width, height).data
  const alpha = new Uint8Array(width * height)
  for (let i = 0; i < alpha.length; i += 1) {
    alpha[i] = data[i * 4 + 3] ?? 0
  }
  return alpha
}

function hasAnyInk(alpha: Uint8Array): boolean {
  for (let i = 0; i < alpha.length; i += 1) {
    if ((alpha[i] ?? 0) > 16) return true
  }
  return false
}

function differsFromBaseline(a: Uint8Array, b: Uint8Array): boolean {
  let diffCount = 0
  const len = Math.min(a.length, b.length)
  for (let i = 0; i < len; i += 1) {
    if (Math.abs((a[i] ?? 0) - (b[i] ?? 0)) > 16) {
      diffCount += 1
      if (diffCount >= 8) return true
    }
  }
  return false
}

function dedupePresetsByLabel(
  presets: readonly SystemFontPreset[],
): SystemFontPreset[] {
  const seen = new Set<string>()
  const out: SystemFontPreset[] = []
  for (const item of presets) {
    if (seen.has(item.label)) continue
    seen.add(item.label)
    out.push(item)
  }
  return out
}

/**
 * 探测当前设备实际已安装的系统字体预设，过滤掉本机不存在（会被浏览器静默回退到默认黑体）的条目：
 * - 若已获取来自 Tauri `fontdb` 或 Chromium `queryLocalFonts` 的系统清单，直接精确匹配过滤；
 * - 否则在离屏 Canvas 上绘制特征字形（`永` + `g`），与 `sans-serif` / `serif` / `monospace`
 *   三组通用基线逐像素比对，精准识别等宽中文字体（宋体/楷体/仿宋/黑体）是否真实生效；
 * - 无真实 Canvas 渲染能力的无头测试环境自动降级，避免阻塞单元测试。
 *
 * # 参数
 * - `presets`：待过滤的跨平台系统字体候选列表
 * - `knownInstalledFonts`：可选已枚举到的权威本机字体名列表
 *
 * # 返回值
 * - `SystemFontPreset[]`：当前设备真实可用且按展示名去重后的预设列表
 */
export function detectInstalledSystemFontPresets(
  presets: readonly SystemFontPreset[] = SYSTEM_FONT_QUICK_PRESETS,
  knownInstalledFonts?: readonly string[] | null,
): SystemFontPreset[] {
  if (knownInstalledFonts && knownInstalledFonts.length > 0) {
    const installedSet = new Set(
      knownInstalledFonts.map((name) => name.trim().toLowerCase()),
    )
    return dedupePresetsByLabel(
      presets.filter((item) => installedSet.has(item.family.toLowerCase())),
    )
  }

  if (typeof document === 'undefined') {
    return dedupePresetsByLabel(presets)
  }

  const width = 48
  const height = 44
  let canvas: HTMLCanvasElement
  let ctx: CanvasRenderingContext2D | null = null
  try {
    canvas = document.createElement('canvas')
    canvas.width = width
    canvas.height = height
    ctx = canvas.getContext('2d', { willReadFrequently: true })
  } catch {
    ctx = null
  }
  if (!ctx) {
    return dedupePresetsByLabel(presets)
  }

  const baselineSignatures = GENERIC_BASELINES.map((base) =>
    captureGlyphAlpha(ctx, width, height, base),
  )
  // jsdom 等无光栅化环境画布全为空白，此时无法区分字体，优雅回退不误伤全部预设
  if (!baselineSignatures.some(hasAnyInk)) {
    return dedupePresetsByLabel(presets)
  }

  const available: SystemFontPreset[] = []
  for (const preset of presets) {
    let ok = fontAvailabilityCache.get(preset.family)
    if (ok === undefined) {
      const escaped = escapeCssFontFamily(preset.family)
      ok = GENERIC_BASELINES.some((base, idx) => {
        const sig = captureGlyphAlpha(
          ctx,
          width,
          height,
          `"${escaped}", ${base}`,
        )
        const baseSig = baselineSignatures[idx]
        return baseSig ? differsFromBaseline(sig, baseSig) : false
      })
      fontAvailabilityCache.set(preset.family, ok)
    }
    if (ok) {
      available.push(preset)
    }
  }

  return dedupePresetsByLabel(available)
}

/** 清除系统字体可用性探测缓存（供测试或外部刷新使用）。 */
export function clearSystemFontAvailabilityCache(): void {
  fontAvailabilityCache.clear()
}

/** 内存中已拉取的自定义字体二进制缓存（按 `fontId` 复用，切皮肤或弹 PiP 小窗零重复请求）。 */
const fontBinaryCache = new Map<number, ArrayBuffer>()
const inflightBinary = new Map<number, Promise<ArrayBuffer>>()
/** 记录每个 `Document` 已注册过的 `family`（`WeakMap` 自动随 PiP 窗口关闭回收）。 */
const registeredFamiliesByDoc = new WeakMap<Document, Set<string>>()
/** 记录每个 `Document` 正在进行中的 `FontFace` 注册 Promise，防止多组件并发触发重复 `fonts.add`。 */
const inflightRegisterByDoc = new WeakMap<
  Document,
  Map<string, Promise<boolean>>
>()

/**
 * 构造安全的歌词 `font-family` CSS 字符串：
 * - 自动为包含空格或特殊字符的字体名补齐转义双引号；
 * - 始终追加 `var(--font-sans)` 回退栈，避免日韩/生僻字或符号出现豆腐块；
 * - 未指定字体时返回 `undefined`（继承页面默认无衬线字体）。
 *
 * # 参数
 * - `family`：选定的歌词字体族名（`null` 表示跟随界面默认）
 *
 * # 返回值
 * - `string | undefined`：可直接传给 `style.fontFamily` 的值
 */
export function buildLyricsFontStack(
  family: string | null | undefined,
): string | undefined {
  const cleaned = family?.replace(/[;{}<>]/g, '').trim()
  if (!cleaned) return undefined
  const escaped = cleaned.replace(/\\/g, '\\\\').replace(/"/g, '\\"')
  return `"${escaped}", var(--font-sans)`
}

/**
 * 为指定 `Document`（主窗口、Document PiP 小窗或独立桌面歌词 WebView）动态加载并注册服务端自定义字体：
 * - 通过带 Bearer Token 的 `fetchCustomFontBinary` 获取字节流（规避 `@font-face url()` 开启鉴权 401）；
 * - 使用标准 `FontFace` API 注册到 `targetDoc.fonts`，同文档同 `family` 幂等跳过。
 *
 * # 参数
 * - `fontId`：服务端自定义字体 ID
 * - `family`：注册到 `FontFace` 的字体族名（如 `MeloCustomFont-xxxxxxxxxxxx`）
 * - `targetDoc`：目标文档（默认当前 `document`）
 *
 * # 返回值
 * - `Promise<boolean>`：是否成功就绪（`FontFace` 不可用或请求失败时安全返回 `false` 并保持回退字体）
 */
export async function ensureCustomLyricsFontLoaded(
  fontId: number,
  family: string,
  targetDoc: Document = document,
): Promise<boolean> {
  if (
    !Number.isInteger(fontId) ||
    fontId <= 0 ||
    !family.trim() ||
    typeof FontFace === 'undefined' ||
    !targetDoc?.fonts
  ) {
    return false
  }

  let registered = registeredFamiliesByDoc.get(targetDoc)
  if (!registered) {
    registered = new Set<string>()
    registeredFamiliesByDoc.set(targetDoc, registered)
  }
  if (registered.has(family)) {
    return true
  }

  let docInflight = inflightRegisterByDoc.get(targetDoc)
  if (!docInflight) {
    docInflight = new Map<string, Promise<boolean>>()
    inflightRegisterByDoc.set(targetDoc, docInflight)
  }
  const existingTask = docInflight.get(family)
  if (existingTask) {
    return existingTask
  }

  const task = (async () => {
    try {
      let buffer = fontBinaryCache.get(fontId)
      if (!buffer) {
        let pending = inflightBinary.get(fontId)
        if (!pending) {
          pending = fetchCustomFontBinary(fontId).finally(() => {
            inflightBinary.delete(fontId)
          })
          inflightBinary.set(fontId, pending)
        }
        buffer = await pending
        fontBinaryCache.set(fontId, buffer)
      }

      // `FontFace` 接收 ArrayBuffer 副本，避免跨 Document（如主窗 + PiP 窗）共享底层 buffer 异常
      const face = new FontFace(family, buffer.slice(0))
      const loaded = await face.load()
      targetDoc.fonts.add(loaded)
      registered.add(family)
      return true
    } catch {
      return false
    } finally {
      docInflight.delete(family)
    }
  })()

  docInflight.set(family, task)
  return task
}

/**
 * 清除指定字体的内存缓存（删除字体后调用）。
 *
 * # 参数
 * - `fontId`：已删除的自定义字体 ID
 *
 * # 返回值
 * - 无
 */
export function invalidateCustomFontCache(fontId?: number): void {
  if (fontId == null) {
    fontBinaryCache.clear()
    return
  }
  fontBinaryCache.delete(fontId)
}

/** 浏览器 Local Font Access API 能力判断（仅 Chromium 系桌面浏览器支持）。 */
export function supportsBrowserLocalFonts(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof (window as unknown as { queryLocalFonts?: unknown })
      .queryLocalFonts === 'function'
  )
}

/**
 * 枚举本机已安装的系统字体家族列表：
 * - Tauri 桌面端走纯 Rust `fontdb` 原生命令 `desktop_list_system_fonts`；
 * - Chromium 浏览器在用户交互触发下调用 `window.queryLocalFonts()`；
 * - 其余浏览器返回 `null`，由 UI 引导使用常见预设或手动输入字体名。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<string[] | null>`：去重排序后的系统字体族名列表；不可用或被拒时返回 `null`
 */
export async function enumerateSystemFonts(): Promise<string[] | null> {
  if (isTauriDesktop()) {
    const raw = await listDesktopSystemFonts()
    if (!raw) return null
    const unique = Array.from(
      new Set(raw.map((s) => s.trim()).filter((s) => s && !s.startsWith('.'))),
    )
    return unique.sort((a, b) => a.localeCompare(b, 'zh-Hans-CN'))
  }
  if (!supportsBrowserLocalFonts()) {
    return null
  }
  try {
    const queryLocalFonts = (
      window as unknown as {
        queryLocalFonts: () => Promise<Array<{ family?: string }>>
      }
    ).queryLocalFonts
    const entries = await queryLocalFonts()
    const set = new Set<string>()
    for (const item of entries) {
      const fam = item.family?.trim()
      if (fam && !fam.startsWith('.')) {
        set.add(fam)
      }
    }
    return Array.from(set).sort((a, b) => a.localeCompare(b, 'zh-Hans-CN'))
  } catch {
    return null
  }
}
