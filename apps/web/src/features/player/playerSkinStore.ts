import { create } from 'zustand'

/** 沉浸播放页内置皮肤 ID（后续支持平滑扩展新皮肤）。 */
export type PlayerSkinId =
  'classic-vinyl' | 'album-aurora' | 'lyric-cinema' | 'retro-tape'

/** 播放页封面取色背景基调。 */
export type PlayerBgTone = 'light' | 'dark'

/** 封面与歌词版式对齐。 */
export type PlayerLyricsAlign = 'left' | 'center'

/** 歌词高亮动效风格（逐字轻盈渐变 / 逐字微弹 / 柔光渐显 / 简约）。 */
export type PlayerLyricsMotion = 'glow' | 'bounce' | 'fade' | 'simple'

/** 实时音频频谱样式（对齐参考图 5 档）。 */
export type SpectrumStyle = 'none' | 'bars' | 'wave' | 'fine-bars' | 'hills'

export interface PlayerSkinPreset {
  id: PlayerSkinId
  name: string
  tagline: string
  /** 是否向用户开放颜色/版式/歌词动效/频谱等细项配置。 */
  configurable: boolean
  /** 是否自带独立动效视觉（如流动光斑、磁带卷轴）。 */
  animated: boolean
  /** 预览卡片渐变背景。 */
  previewGradient: string
}

/** 内置 4 套不同气质的播放页皮肤（前 2 套可深度自定义，后 2 套自带专属动效免配置）。 */
export const PLAYER_SKINS: readonly PlayerSkinPreset[] = [
  {
    id: 'classic-vinyl',
    name: '经典黑胶',
    tagline: '旋转黑胶 + 金属唱针，支持完整外观与频谱定制',
    configurable: true,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #eef4ff 0%, #e6dcff 55%, #d6f1ff 100%)',
  },
  {
    id: 'album-aurora',
    name: '流光方封',
    tagline: '纯净大方形专辑封面，支持完整外观与频谱定制',
    configurable: true,
    animated: false,
    previewGradient:
      'linear-gradient(135deg, #fff3e6 0%, #f5e6ff 55%, #e2f2ff 100%)',
  },
  {
    id: 'lyric-cinema',
    name: '流动歌词',
    tagline: '自带封面双色呼吸光斑动效，极简纯净免配置',
    configurable: false,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #162238 0%, #2a1d3d 55%, #163038 100%)',
  },
  {
    id: 'retro-tape',
    name: '复古磁带',
    tagline: '经典双卷轴磁带机旋转动效，模拟暖色声场免配置',
    configurable: false,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #27211d 0%, #3d2f24 55%, #1b1714 100%)',
  },
] as const

const DEFAULT_SKIN_PRESET: PlayerSkinPreset = {
  id: 'classic-vinyl',
  name: '经典黑胶',
  tagline: '旋转黑胶 + 金属唱针，支持完整外观与频谱定制',
  configurable: true,
  animated: true,
  previewGradient:
    'linear-gradient(135deg, #eef4ff 0%, #e6dcff 55%, #d6f1ff 100%)',
}

/**
 * 按 ID 获取播放页皮肤元信息（找不到时稳定回退到默认「经典黑胶」皮肤）。
 *
 * # 参数
 * - `skinId`：皮肤 ID
 *
 * # 返回值
 * - `PlayerSkinPreset`：对应皮肤预设
 */
export function getPlayerSkinPreset(skinId: PlayerSkinId): PlayerSkinPreset {
  return PLAYER_SKINS.find((item) => item.id === skinId) ?? DEFAULT_SKIN_PRESET
}

export interface SpectrumStyleOption {
  id: SpectrumStyle
  label: string
}

export const SPECTRUM_STYLE_OPTIONS: readonly SpectrumStyleOption[] = [
  { id: 'none', label: '无频谱' },
  { id: 'bars', label: '律动双层柱' },
  { id: 'wave', label: '双轨丝带波' },
  { id: 'fine-bars', label: '细密声纹条' },
  { id: 'hills', label: '山峦极光波' },
] as const

const STORAGE_KEY = 'melo.v2.playerSkin'

interface PersistedPlayerSkin {
  skinId: PlayerSkinId
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  lyricsMotion: PlayerLyricsMotion
  /** 非当前行歌词模糊程度（`0..=4` px）。 */
  lyricsBlur: number
  spectrumStyle: SpectrumStyle
}

const DEFAULT_CONFIG: PersistedPlayerSkin = {
  skinId: 'classic-vinyl',
  followAppTheme: false,
  bgTone: 'light',
  lyricsAlign: 'left',
  lyricsMotion: 'glow',
  lyricsBlur: 0.6,
  spectrumStyle: 'hills',
}

function loadPersisted(): PersistedPlayerSkin {
  if (typeof window === 'undefined') return DEFAULT_CONFIG
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (!raw) return DEFAULT_CONFIG
    const parsed = JSON.parse(raw) as Partial<PersistedPlayerSkin>
    const skinOk = PLAYER_SKINS.some((s) => s.id === parsed.skinId)
    const specOk = SPECTRUM_STYLE_OPTIONS.some(
      (s) => s.id === parsed.spectrumStyle,
    )
    return {
      skinId: skinOk && parsed.skinId ? parsed.skinId : DEFAULT_CONFIG.skinId,
      followAppTheme:
        typeof parsed.followAppTheme === 'boolean'
          ? parsed.followAppTheme
          : DEFAULT_CONFIG.followAppTheme,
      bgTone:
        parsed.bgTone === 'light' || parsed.bgTone === 'dark'
          ? parsed.bgTone
          : DEFAULT_CONFIG.bgTone,
      lyricsAlign:
        parsed.lyricsAlign === 'left' || parsed.lyricsAlign === 'center'
          ? parsed.lyricsAlign
          : DEFAULT_CONFIG.lyricsAlign,
      lyricsMotion:
        parsed.lyricsMotion === 'glow' ||
        parsed.lyricsMotion === 'bounce' ||
        parsed.lyricsMotion === 'fade' ||
        parsed.lyricsMotion === 'simple'
          ? parsed.lyricsMotion
          : DEFAULT_CONFIG.lyricsMotion,
      lyricsBlur:
        typeof parsed.lyricsBlur === 'number' &&
        Number.isFinite(parsed.lyricsBlur)
          ? Math.max(0, Math.min(4, parsed.lyricsBlur))
          : DEFAULT_CONFIG.lyricsBlur,
      spectrumStyle:
        specOk && parsed.spectrumStyle
          ? parsed.spectrumStyle
          : DEFAULT_CONFIG.spectrumStyle,
    }
  } catch {
    return DEFAULT_CONFIG
  }
}

function savePersisted(next: PersistedPlayerSkin): void {
  if (typeof window === 'undefined') return
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(next))
  } catch {
    // 忽略受限存储
  }
}

interface PlayerSkinStoreState extends PersistedPlayerSkin {
  setSkinId: (skinId: PlayerSkinId) => void
  setFollowAppTheme: (follow: boolean) => void
  setBgTone: (tone: PlayerBgTone) => void
  setLyricsAlign: (align: PlayerLyricsAlign) => void
  setLyricsMotion: (motion: PlayerLyricsMotion) => void
  setLyricsBlur: (blur: number) => void
  setSpectrumStyle: (style: SpectrumStyle) => void
}

const initial = loadPersisted()

export const usePlayerSkinStore = create<PlayerSkinStoreState>((set, get) => {
  const patch = (partial: Partial<PersistedPlayerSkin>) => {
    const curr = get()
    const next: PersistedPlayerSkin = {
      skinId: partial.skinId ?? curr.skinId,
      followAppTheme: partial.followAppTheme ?? curr.followAppTheme,
      bgTone: partial.bgTone ?? curr.bgTone,
      lyricsAlign: partial.lyricsAlign ?? curr.lyricsAlign,
      lyricsMotion: partial.lyricsMotion ?? curr.lyricsMotion,
      lyricsBlur: partial.lyricsBlur ?? curr.lyricsBlur,
      spectrumStyle: partial.spectrumStyle ?? curr.spectrumStyle,
    }
    set(next)
    savePersisted(next)
  }

  return {
    ...initial,
    setSkinId: (skinId) => patch({ skinId }),
    setFollowAppTheme: (followAppTheme) => patch({ followAppTheme }),
    setBgTone: (bgTone) => patch({ bgTone }),
    setLyricsAlign: (lyricsAlign) => patch({ lyricsAlign }),
    setLyricsMotion: (lyricsMotion) => patch({ lyricsMotion }),
    setLyricsBlur: (lyricsBlur) =>
      patch({ lyricsBlur: Math.max(0, Math.min(4, lyricsBlur)) }),
    setSpectrumStyle: (spectrumStyle) => patch({ spectrumStyle }),
  }
})
