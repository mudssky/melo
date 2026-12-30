import { fetchCustomFontBinary, isTauriDesktop } from '../../api/client'
import { listDesktopSystemFonts } from '../../desktop/bridge'

/** 常见跨平台中文字体快捷推荐（供浏览器不支持 Local Font Access API 时一键点选）。 */
export interface SystemFontPreset {
  family: string
  label: string
  hint: string
}

export const SYSTEM_FONT_QUICK_PRESETS: readonly SystemFontPreset[] = [
  {
    family: 'LXGW WenKai',
    label: '霞鹜文楷',
    hint: '需本机已安装或下方一键拉取',
  },
  { family: 'PingFang SC', label: '苹方', hint: 'macOS / iOS 现代无衬线' },
  { family: 'Songti SC', label: '华文宋体', hint: '古风与古典衬线感' },
  { family: 'Kaiti SC', label: '华文楷体', hint: '温润书卷楷体' },
  {
    family: 'Noto Serif CJK SC',
    label: '思源宋体',
    hint: 'Linux / 跨平台人文衬线',
  },
  { family: 'Microsoft YaHei', label: '微软雅黑', hint: 'Windows 清晰无衬线' },
] as const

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
