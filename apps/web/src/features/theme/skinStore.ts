import { create } from 'zustand'

export type SkinId =
  | 'studio-paper'
  | 'pure-cloud'
  | 'matcha-mist'
  | 'studio-obsidian'
  | 'midnight-ocean'

/** 界面整体字号缩放档位（百分比，与 Askify 保持同一体验）。 */
export type UiFontScale = 90 | 100 | 110 | 120 | 130

/** 界面字体风格预设（避免中英文混排高度参差）。 */
export type UiFontPreset = 'default' | 'wenkai' | 'serif'

export interface SkinPreset {
  id: SkinId
  name: string
  mode: 'light' | 'dark'
  swatch: string
  defaultAccent: string
}

export interface FontPresetOption {
  id: UiFontPreset
  name: string
  stack: string
}

/** 界面整体字号缩放可选档位。 */
export const UI_FONT_SCALE_OPTIONS: readonly UiFontScale[] = [
  90, 100, 110, 120, 130,
] as const

/** 简中友好字体预设（统一 CJK 基线与字高，移除偏扁的 Microsoft YaHei UI）。 */
export const UI_FONT_PRESETS: readonly FontPresetOption[] = [
  {
    id: 'default',
    name: '系统无衬线',
    stack:
      '-apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Noto Sans CJK SC", "Source Han Sans SC", "Segoe UI", sans-serif',
  },
  {
    id: 'wenkai',
    name: '霞鹜文楷',
    stack:
      '"LXGW WenKai", "Kaiti SC", "STKaiti", "KaiTi", "PingFang SC", "Microsoft YaHei", serif',
  },
  {
    id: 'serif',
    name: '衬线书卷',
    stack:
      '"Songti SC", "STSong", "Noto Serif CJK SC", "Source Han Serif SC", "SimSun", Georgia, serif',
  },
] as const

/** 初版内置的 5 套精选皮肤（3 浅 + 2 深，默认浅色 Studio Paper）。 */
export const SKIN_PRESETS: readonly SkinPreset[] = [
  {
    id: 'studio-paper',
    name: '暖纸白（默认）',
    mode: 'light',
    swatch: 'linear-gradient(135deg, #f6f5f1 55%, #b57420 55%)',
    defaultAccent: '#b57420',
  },
  {
    id: 'pure-cloud',
    name: '纯净雪白',
    mode: 'light',
    swatch: 'linear-gradient(135deg, #f5f7fb 55%, #2563eb 55%)',
    defaultAccent: '#2563eb',
  },
  {
    id: 'matcha-mist',
    name: '青岚浅绿',
    mode: 'light',
    swatch: 'linear-gradient(135deg, #f2f7f4 55%, #148f68 55%)',
    defaultAccent: '#148f68',
  },
  {
    id: 'studio-obsidian',
    name: '发烧友暗房',
    mode: 'dark',
    swatch: 'linear-gradient(135deg, #0c0d0f 55%, #e0a85c 55%)',
    defaultAccent: '#e0a85c',
  },
  {
    id: 'midnight-ocean',
    name: '深海夜听',
    mode: 'dark',
    swatch: 'linear-gradient(135deg, #0b111c 55%, #5ca8ff 55%)',
    defaultAccent: '#5ca8ff',
  },
] as const

export const ACCENT_SWATCHES = [
  '#b57420',
  '#148f68',
  '#2563eb',
  '#d9485f',
  '#7c5cbf',
  '#e0a85c',
] as const

const STORAGE_KEY = 'melo.v2.skin'

interface PersistedSkin {
  skinId: SkinId
  customAccent: string | null
  vinylCover: boolean
  fontScale: UiFontScale
  fontPreset: UiFontPreset
}

function isFontScale(value: unknown): value is UiFontScale {
  return (
    value === 90 ||
    value === 100 ||
    value === 110 ||
    value === 120 ||
    value === 130
  )
}

function isFontPreset(value: unknown): value is UiFontPreset {
  return value === 'default' || value === 'wenkai' || value === 'serif'
}

/**
 * 从 `localStorage` 读取已持久化的皮肤与排版配置。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `PersistedSkin`：已恢复或默认的皮肤配置
 */
function loadPersistedSkin(): PersistedSkin {
  const fallback: PersistedSkin = {
    skinId: 'studio-paper',
    customAccent: null,
    vinylCover: false,
    fontScale: 100,
    fontPreset: 'default',
  }
  if (typeof window === 'undefined') return fallback
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (!raw) return fallback
    const parsed = JSON.parse(raw) as Partial<PersistedSkin>
    const valid = SKIN_PRESETS.some((preset) => preset.id === parsed.skinId)
    return {
      skinId: valid && parsed.skinId ? parsed.skinId : fallback.skinId,
      customAccent:
        typeof parsed.customAccent === 'string' &&
        parsed.customAccent.startsWith('#')
          ? parsed.customAccent
          : null,
      vinylCover: Boolean(parsed.vinylCover),
      fontScale: isFontScale(parsed.fontScale)
        ? parsed.fontScale
        : fallback.fontScale,
      fontPreset: isFontPreset(parsed.fontPreset)
        ? parsed.fontPreset
        : fallback.fontPreset,
    }
  } catch {
    return fallback
  }
}

/**
 * 将当前皮肤、强调色、字号缩放与字体栈应用到 `document.documentElement` CSS Variables。
 *
 * # 参数
 * - `skinId`：皮肤预设 ID
 * - `customAccent`：可选自定义十六进制强调色
 * - `fontScale`：界面整体字号缩放百分比（90..=130）
 * - `fontPreset`：界面字体预设 ID
 *
 * # 返回值
 * - 无
 */
export function applySkinToDocument(
  skinId: SkinId,
  customAccent: string | null,
  fontScale: UiFontScale = 100,
  fontPreset: UiFontPreset = 'default',
): void {
  if (typeof document === 'undefined') return
  const root = document.documentElement
  if (skinId === 'studio-paper') {
    root.removeAttribute('data-skin')
  } else {
    root.setAttribute('data-skin', skinId)
  }

  if (customAccent) {
    root.style.setProperty('--accent-primary', customAccent)
    root.style.setProperty('--accent-soft', `${customAccent}22`)
  } else {
    root.style.removeProperty('--accent-primary')
    root.style.removeProperty('--accent-soft')
  }

  root.style.setProperty('--ui-font-scale', String(fontScale / 100))
  const preset =
    UI_FONT_PRESETS.find((item) => item.id === fontPreset) ?? UI_FONT_PRESETS[0]
  root.style.setProperty('--font-sans', preset.stack)
}

interface SkinStoreState {
  skinId: SkinId
  customAccent: string | null
  vinylCover: boolean
  fontScale: UiFontScale
  fontPreset: UiFontPreset
  setSkin: (skinId: SkinId) => void
  setCustomAccent: (hex: string | null) => void
  toggleVinylCover: () => void
  setFontScale: (scale: UiFontScale) => void
  setFontPreset: (preset: UiFontPreset) => void
  hydrate: () => void
}

const initial = loadPersistedSkin()

export const useSkinStore = create<SkinStoreState>((set, get) => ({
  ...initial,

  setSkin: (skinId) => {
    const { vinylCover, fontScale, fontPreset } = get()
    set({ skinId, customAccent: null })
    applySkinToDocument(skinId, null, fontScale, fontPreset)
    persistSkin({
      skinId,
      customAccent: null,
      vinylCover,
      fontScale,
      fontPreset,
    })
  },

  setCustomAccent: (customAccent) => {
    const { skinId, vinylCover, fontScale, fontPreset } = get()
    set({ customAccent })
    applySkinToDocument(skinId, customAccent, fontScale, fontPreset)
    persistSkin({ skinId, customAccent, vinylCover, fontScale, fontPreset })
  },

  toggleVinylCover: () => {
    const { skinId, customAccent, vinylCover, fontScale, fontPreset } = get()
    const next = !vinylCover
    set({ vinylCover: next })
    persistSkin({
      skinId,
      customAccent,
      vinylCover: next,
      fontScale,
      fontPreset,
    })
  },

  setFontScale: (fontScale) => {
    const { skinId, customAccent, vinylCover, fontPreset } = get()
    set({ fontScale })
    applySkinToDocument(skinId, customAccent, fontScale, fontPreset)
    persistSkin({ skinId, customAccent, vinylCover, fontScale, fontPreset })
  },

  setFontPreset: (fontPreset) => {
    const { skinId, customAccent, vinylCover, fontScale } = get()
    set({ fontPreset })
    applySkinToDocument(skinId, customAccent, fontScale, fontPreset)
    persistSkin({ skinId, customAccent, vinylCover, fontScale, fontPreset })
  },

  hydrate: () => {
    const loaded = loadPersistedSkin()
    set(loaded)
    applySkinToDocument(
      loaded.skinId,
      loaded.customAccent,
      loaded.fontScale,
      loaded.fontPreset,
    )
  },
}))

/**
 * 持久化皮肤与排版偏好到 `localStorage`。
 *
 * # 参数
 * - `prefs`：待持久化的外观配置
 *
 * # 返回值
 * - 无
 */
function persistSkin(prefs: PersistedSkin): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(prefs))
  } catch {
    // 隐私模式或存储受限时静默忽略
  }
}
