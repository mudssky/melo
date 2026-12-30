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

/** 实时音频频谱样式（对齐 5 档可视化）。 */
export type SpectrumStyle = 'none' | 'bars' | 'wave' | 'fine-bars' | 'hills'

/** 跟随具体皮肤独立记忆的专属外观配置（背景与舞台版式）。 */
export interface PerSkinAppearance {
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
}

export interface PlayerSkinPreset {
  id: PlayerSkinId
  name: string
  tagline: string
  /** 是否开放该皮肤专属的背景/版式定制入口（卡片右下角显示编辑图标）。 */
  configurable: boolean
  /** 是否自带独立动效视觉（如旋转唱片、流动光斑、磁带卷轴）。 */
  animated: boolean
  /** 预览卡片渐变背景。 */
  previewGradient: string
  /** 该皮肤的默认专属外观配置。 */
  defaultAppearance: PerSkinAppearance
}

/** 内置 4 套不同气质的播放页皮肤（前 2 套开放专属外观定制，后 2 套自带固定暗色舞台）。 */
export const PLAYER_SKINS: readonly PlayerSkinPreset[] = [
  {
    id: 'classic-vinyl',
    name: '经典黑胶',
    tagline: '旋转彩胶 + 金属唱针，支持浅深背景与版式定制',
    configurable: true,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #eef4ff 0%, #e6dcff 55%, #d6f1ff 100%)',
    defaultAppearance: {
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
    },
  },
  {
    id: 'album-aurora',
    name: '流光方封',
    tagline: '纯净大方形专辑封面，支持浅深背景与版式定制',
    configurable: true,
    animated: false,
    previewGradient:
      'linear-gradient(135deg, #fff3e6 0%, #f5e6ff 55%, #e2f2ff 100%)',
    defaultAppearance: {
      followAppTheme: false,
      bgTone: 'light',
      lyricsAlign: 'left',
    },
  },
  {
    id: 'lyric-cinema',
    name: '流动歌词',
    tagline: '全幅居中歌词 + 封面双色呼吸光斑舞台',
    configurable: false,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #162238 0%, #2a1d3d 55%, #163038 100%)',
    defaultAppearance: {
      followAppTheme: false,
      bgTone: 'dark',
      lyricsAlign: 'center',
    },
  },
  {
    id: 'retro-tape',
    name: '复古磁带',
    tagline: '经典双卷轴磁带机旋转动效与暖色声场',
    configurable: false,
    animated: true,
    previewGradient:
      'linear-gradient(135deg, #27211d 0%, #3d2f24 55%, #1b1714 100%)',
    defaultAppearance: {
      followAppTheme: false,
      bgTone: 'dark',
      lyricsAlign: 'left',
    },
  },
] as const

const DEFAULT_SKIN_PRESET: PlayerSkinPreset = PLAYER_SKINS[0]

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

export interface LyricsMotionOption {
  id: PlayerLyricsMotion
  label: string
  hint: string
}

export const LYRICS_MOTION_OPTIONS: readonly LyricsMotionOption[] = [
  { id: 'glow', label: '轻盈渐变', hint: '逐字柔滑羽化扫色与轻浮光' },
  { id: 'bounce', label: '逐字微弹', hint: '唱到即轻弹上浮，律动感十足' },
  { id: 'fade', label: '柔光渐显', hint: '整行柔和跨色渐变与柔光呼吸' },
  { id: 'simple', label: '简约', hint: '利落纯色切换，无额外特效' },
] as const

export function getLyricsMotionLabel(motion: PlayerLyricsMotion): string {
  return (
    LYRICS_MOTION_OPTIONS.find((item) => item.id === motion)?.label ??
    '轻盈渐变'
  )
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

export function getSpectrumStyleLabel(style: SpectrumStyle): string {
  return (
    SPECTRUM_STYLE_OPTIONS.find((item) => item.id === style)?.label ??
    '山峦极光波'
  )
}

const STORAGE_KEY = 'melo.v2.playerSkin'

export type SkinAppearanceMap = Record<PlayerSkinId, PerSkinAppearance>

/** 持久化数据结构：顶层包含当前选中皮肤、按皮肤独立记忆的专属外观，以及跨皮肤共享的全局歌词/频谱表现。 */
export interface PersistedPlayerSkin {
  skinId: PlayerSkinId
  /** 按皮肤独立记忆的专属外观（背景色、跟随主题、版式）。 */
  skinConfigs: SkinAppearanceMap
  /** 当前激活皮肤的外观投影（便于消费者直接订阅）。 */
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  /** 全局共享：歌词动效风格（跨全部皮肤生效）。 */
  lyricsMotion: PlayerLyricsMotion
  /** 全局共享：非当前行歌词模糊程度（`0..=4` px，跨全部皮肤生效）。 */
  lyricsBlur: number
  /** 全局共享：实时音频频谱样式（跨全部皮肤生效）。 */
  spectrumStyle: SpectrumStyle
}

export function buildDefaultSkinConfigs(): SkinAppearanceMap {
  return {
    'classic-vinyl': {
      ...getPlayerSkinPreset('classic-vinyl').defaultAppearance,
    },
    'album-aurora': {
      ...getPlayerSkinPreset('album-aurora').defaultAppearance,
    },
    'lyric-cinema': {
      ...getPlayerSkinPreset('lyric-cinema').defaultAppearance,
    },
    'retro-tape': { ...getPlayerSkinPreset('retro-tape').defaultAppearance },
  }
}

function sanitizeAppearance(
  raw: Partial<PerSkinAppearance> | undefined,
  fallback: PerSkinAppearance,
): PerSkinAppearance {
  return {
    followAppTheme:
      typeof raw?.followAppTheme === 'boolean'
        ? raw.followAppTheme
        : fallback.followAppTheme,
    bgTone:
      raw?.bgTone === 'light' || raw?.bgTone === 'dark'
        ? raw.bgTone
        : fallback.bgTone,
    lyricsAlign:
      raw?.lyricsAlign === 'left' || raw?.lyricsAlign === 'center'
        ? raw.lyricsAlign
        : fallback.lyricsAlign,
  }
}

function buildDefaultState(): PersistedPlayerSkin {
  const skinConfigs = buildDefaultSkinConfigs()
  const active = skinConfigs['classic-vinyl']
  return {
    skinId: 'classic-vinyl',
    skinConfigs,
    followAppTheme: active.followAppTheme,
    bgTone: active.bgTone,
    lyricsAlign: active.lyricsAlign,
    lyricsMotion: 'glow',
    lyricsBlur: 0.6,
    spectrumStyle: 'hills',
  }
}

function loadPersisted(): PersistedPlayerSkin {
  const defaults = buildDefaultState()
  if (typeof window === 'undefined') return defaults
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (!raw) return defaults
    const parsed = JSON.parse(raw) as Partial<PersistedPlayerSkin>
    const skinOk = PLAYER_SKINS.some((s) => s.id === parsed.skinId)
    const skinId: PlayerSkinId =
      skinOk && parsed.skinId ? parsed.skinId : defaults.skinId

    const skinConfigs = buildDefaultSkinConfigs()
    if (parsed.skinConfigs && typeof parsed.skinConfigs === 'object') {
      for (const preset of PLAYER_SKINS) {
        skinConfigs[preset.id] = sanitizeAppearance(
          parsed.skinConfigs[preset.id],
          preset.defaultAppearance,
        )
      }
    } else {
      // 兼容旧版扁平快照：将历史背景/版式迁移到当前激活的可定制皮肤
      skinConfigs[skinId] = sanitizeAppearance(
        {
          followAppTheme: parsed.followAppTheme,
          bgTone: parsed.bgTone,
          lyricsAlign: parsed.lyricsAlign,
        },
        skinConfigs[skinId],
      )
    }

    const specOk = SPECTRUM_STYLE_OPTIONS.some(
      (s) => s.id === parsed.spectrumStyle,
    )
    const activeAppearance = skinConfigs[skinId]

    return {
      skinId,
      skinConfigs,
      followAppTheme: activeAppearance.followAppTheme,
      bgTone: activeAppearance.bgTone,
      lyricsAlign: activeAppearance.lyricsAlign,
      lyricsMotion:
        parsed.lyricsMotion === 'glow' ||
        parsed.lyricsMotion === 'bounce' ||
        parsed.lyricsMotion === 'fade' ||
        parsed.lyricsMotion === 'simple'
          ? parsed.lyricsMotion
          : defaults.lyricsMotion,
      lyricsBlur:
        typeof parsed.lyricsBlur === 'number' &&
        Number.isFinite(parsed.lyricsBlur)
          ? Math.max(0, Math.min(4, parsed.lyricsBlur))
          : defaults.lyricsBlur,
      spectrumStyle:
        specOk && parsed.spectrumStyle
          ? parsed.spectrumStyle
          : defaults.spectrumStyle,
    }
  } catch {
    return defaults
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
  updateSkinAppearance: (
    skinId: PlayerSkinId,
    partial: Partial<PerSkinAppearance>,
  ) => void
  resetSkinConfig: (skinId: PlayerSkinId) => void
  setLyricsMotion: (motion: PlayerLyricsMotion) => void
  setLyricsBlur: (blur: number) => void
  setSpectrumStyle: (style: SpectrumStyle) => void
}

const initial = loadPersisted()

export const usePlayerSkinStore = create<PlayerSkinStoreState>((set, get) => {
  const commit = (next: PersistedPlayerSkin) => {
    set(next)
    savePersisted(next)
  }

  const updateAppearanceFor = (
    targetSkinId: PlayerSkinId,
    partial: Partial<PerSkinAppearance>,
  ) => {
    const curr = get()
    const base =
      curr.skinConfigs[targetSkinId] ??
      getPlayerSkinPreset(targetSkinId).defaultAppearance
    const updatedTarget: PerSkinAppearance = {
      followAppTheme: partial.followAppTheme ?? base.followAppTheme,
      bgTone: partial.bgTone ?? base.bgTone,
      lyricsAlign: partial.lyricsAlign ?? base.lyricsAlign,
    }
    const nextSkinConfigs: SkinAppearanceMap = {
      ...curr.skinConfigs,
      [targetSkinId]: updatedTarget,
    }
    const activeAppearance = nextSkinConfigs[curr.skinId]
    commit({
      skinId: curr.skinId,
      skinConfigs: nextSkinConfigs,
      followAppTheme: activeAppearance.followAppTheme,
      bgTone: activeAppearance.bgTone,
      lyricsAlign: activeAppearance.lyricsAlign,
      lyricsMotion: curr.lyricsMotion,
      lyricsBlur: curr.lyricsBlur,
      spectrumStyle: curr.spectrumStyle,
    })
  }

  return {
    ...initial,
    setSkinId: (skinId) => {
      const curr = get()
      const activeAppearance =
        curr.skinConfigs[skinId] ??
        getPlayerSkinPreset(skinId).defaultAppearance
      commit({
        skinId,
        skinConfigs: curr.skinConfigs,
        followAppTheme: activeAppearance.followAppTheme,
        bgTone: activeAppearance.bgTone,
        lyricsAlign: activeAppearance.lyricsAlign,
        lyricsMotion: curr.lyricsMotion,
        lyricsBlur: curr.lyricsBlur,
        spectrumStyle: curr.spectrumStyle,
      })
    },
    setFollowAppTheme: (followAppTheme) =>
      updateAppearanceFor(get().skinId, { followAppTheme }),
    setBgTone: (bgTone) => updateAppearanceFor(get().skinId, { bgTone }),
    setLyricsAlign: (lyricsAlign) =>
      updateAppearanceFor(get().skinId, { lyricsAlign }),
    updateSkinAppearance: (targetSkinId, partial) =>
      updateAppearanceFor(targetSkinId, partial),
    resetSkinConfig: (targetSkinId) => {
      const preset = getPlayerSkinPreset(targetSkinId)
      updateAppearanceFor(targetSkinId, { ...preset.defaultAppearance })
    },
    setLyricsMotion: (lyricsMotion) => {
      const curr = get()
      commit({
        skinId: curr.skinId,
        skinConfigs: curr.skinConfigs,
        followAppTheme: curr.followAppTheme,
        bgTone: curr.bgTone,
        lyricsAlign: curr.lyricsAlign,
        lyricsMotion,
        lyricsBlur: curr.lyricsBlur,
        spectrumStyle: curr.spectrumStyle,
      })
    },
    setLyricsBlur: (lyricsBlur) => {
      const curr = get()
      commit({
        skinId: curr.skinId,
        skinConfigs: curr.skinConfigs,
        followAppTheme: curr.followAppTheme,
        bgTone: curr.bgTone,
        lyricsAlign: curr.lyricsAlign,
        lyricsMotion: curr.lyricsMotion,
        lyricsBlur: Math.max(0, Math.min(4, lyricsBlur)),
        spectrumStyle: curr.spectrumStyle,
      })
    },
    setSpectrumStyle: (spectrumStyle) => {
      const curr = get()
      commit({
        skinId: curr.skinId,
        skinConfigs: curr.skinConfigs,
        followAppTheme: curr.followAppTheme,
        bgTone: curr.bgTone,
        lyricsAlign: curr.lyricsAlign,
        lyricsMotion: curr.lyricsMotion,
        lyricsBlur: curr.lyricsBlur,
        spectrumStyle,
      })
    },
  }
})
