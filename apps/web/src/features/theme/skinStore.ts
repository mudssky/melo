import { create } from 'zustand'

export type SkinId =
  | 'studio-paper'
  | 'pure-cloud'
  | 'matcha-mist'
  | 'studio-obsidian'
  | 'midnight-ocean'

export interface SkinPreset {
  id: SkinId
  name: string
  mode: 'light' | 'dark'
  swatch: string
  defaultAccent: string
}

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
}

/**
 * 从 `localStorage` 读取已持久化的皮肤配置。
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
    }
  } catch {
    return fallback
  }
}

/**
 * 将当前皮肤与自定义强调色应用到 `document.documentElement` CSS Variables。
 *
 * # 参数
 * - `skinId`：皮肤预设 ID
 * - `customAccent`：可选自定义十六进制强调色
 *
 * # 返回值
 * - 无
 */
export function applySkinToDocument(
  skinId: SkinId,
  customAccent: string | null,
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
}

interface SkinStoreState {
  skinId: SkinId
  customAccent: string | null
  vinylCover: boolean
  setSkin: (skinId: SkinId) => void
  setCustomAccent: (hex: string | null) => void
  toggleVinylCover: () => void
  hydrate: () => void
}

const initial = loadPersistedSkin()

export const useSkinStore = create<SkinStoreState>((set, get) => ({
  ...initial,

  setSkin: (skinId) => {
    set({ skinId, customAccent: null })
    applySkinToDocument(skinId, null)
    persistSkin(skinId, null, get().vinylCover)
  },

  setCustomAccent: (customAccent) => {
    const { skinId, vinylCover } = get()
    set({ customAccent })
    applySkinToDocument(skinId, customAccent)
    persistSkin(skinId, customAccent, vinylCover)
  },

  toggleVinylCover: () => {
    const next = !get().vinylCover
    set({ vinylCover: next })
    persistSkin(get().skinId, get().customAccent, next)
  },

  hydrate: () => {
    const loaded = loadPersistedSkin()
    set(loaded)
    applySkinToDocument(loaded.skinId, loaded.customAccent)
  },
}))

/**
 * 持久化皮肤偏好到 `localStorage`。
 *
 * # 参数
 * - `skinId`：皮肤 ID
 * - `customAccent`：自定义强调色
 * - `vinylCover`：沉浸页是否默认黑胶态
 *
 * # 返回值
 * - 无
 */
function persistSkin(
  skinId: SkinId,
  customAccent: string | null,
  vinylCover: boolean,
): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(
      STORAGE_KEY,
      JSON.stringify({ skinId, customAccent, vinylCover }),
    )
  } catch {
    // 隐私模式或存储受限时静默忽略
  }
}
