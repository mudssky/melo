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

/**
 * 跟随具体皮肤独立记忆的配置：
 * - `followAppTheme` / `bgTone` / `lyricsAlign`：单皮肤固有舞台外观；
 * - `lyricsMotion` / `lyricsBlur` / `spectrumStyle`：可选单皮肤覆写，为 `null` 或缺省时自动继承全局默认。
 */
export interface PerSkinAppearance {
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  /** 覆写全局歌词动效（`null`/`undefined` 表示跟随全局）。 */
  lyricsMotion?: PlayerLyricsMotion | null
  /** 覆写全局歌词模糊度（`0..=4` px，`null`/`undefined` 表示跟随全局）。 */
  lyricsBlur?: number | null
  /** 覆写全局频谱样式（`null`/`undefined` 表示跟随全局）。 */
  spectrumStyle?: SpectrumStyle | null
}

export interface PlayerSkinPreset {
  id: PlayerSkinId
  name: string
  tagline: string
  /** 是否开放背景浅深与版式定制（所有皮肤均可通过编辑入口覆写歌词动效、模糊度与频谱）。 */
  configurable: boolean
  /** 是否自带独立动效视觉（如旋转唱片、流动光斑、磁带卷轴）。 */
  animated: boolean
  /** 预览卡片渐变背景。 */
  previewGradient: string
  /** 该皮肤的默认专属外观配置。 */
  defaultAppearance: PerSkinAppearance
}

/** 内置 4 套不同气质的播放页皮肤（前 2 套开放背景/版式定制，全部 4 套均支持按需覆写歌词与频谱）。 */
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
      lyricsMotion: null,
      lyricsBlur: null,
      spectrumStyle: null,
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
      lyricsMotion: null,
      lyricsBlur: null,
      spectrumStyle: null,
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
      lyricsMotion: null,
      lyricsBlur: null,
      spectrumStyle: null,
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
      lyricsMotion: null,
      lyricsBlur: null,
      spectrumStyle: null,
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

/** 统计单款皮肤相对于全局默认所启用的覆写项数量（歌词动效 / 模糊度 / 频谱）。 */
export function countSkinOverrides(config: PerSkinAppearance): number {
  let count = 0
  if (config.lyricsMotion != null) count += 1
  if (config.lyricsBlur != null) count += 1
  if (config.spectrumStyle != null) count += 1
  return count
}

const STORAGE_KEY = 'melo.v2.playerSkin'

export type SkinAppearanceMap = Record<PlayerSkinId, PerSkinAppearance>

/**
 * 持久化数据结构：
 * - `globalLyricsMotion` / `globalLyricsBlur` / `globalSpectrumStyle`：跨全部皮肤共享的全局默认表现；
 * - `skinConfigs`：按皮肤独立记忆的固有外观与可选单皮肤覆写；
 * - `followAppTheme` / `bgTone` / `lyricsAlign` / `lyricsMotion` / `lyricsBlur` / `spectrumStyle`：
 *   当前激活皮肤解析后的最终生效值（单皮肤覆写优先，缺省继承全局默认），供 `ImmersivePlayer` 直接订阅。
 */
export interface PersistedPlayerSkin {
  skinId: PlayerSkinId
  skinConfigs: SkinAppearanceMap
  globalLyricsMotion: PlayerLyricsMotion
  globalLyricsBlur: number
  globalSpectrumStyle: SpectrumStyle
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  lyricsMotion: PlayerLyricsMotion
  lyricsBlur: number
  spectrumStyle: SpectrumStyle
}

function isLyricsMotion(val: unknown): val is PlayerLyricsMotion {
  return (
    val === 'glow' || val === 'bounce' || val === 'fade' || val === 'simple'
  )
}

function isSpectrumStyle(val: unknown): val is SpectrumStyle {
  return SPECTRUM_STYLE_OPTIONS.some((s) => s.id === val)
}

function clampBlur(val: number): number {
  return Math.max(0, Math.min(4, Math.round(val * 10) / 10))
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
    lyricsMotion: isLyricsMotion(raw?.lyricsMotion) ? raw.lyricsMotion : null,
    lyricsBlur:
      typeof raw?.lyricsBlur === 'number' && Number.isFinite(raw.lyricsBlur)
        ? clampBlur(raw.lyricsBlur)
        : null,
    spectrumStyle: isSpectrumStyle(raw?.spectrumStyle)
      ? raw.spectrumStyle
      : null,
  }
}

function projectState(base: {
  skinId: PlayerSkinId
  skinConfigs: SkinAppearanceMap
  globalLyricsMotion: PlayerLyricsMotion
  globalLyricsBlur: number
  globalSpectrumStyle: SpectrumStyle
}): PersistedPlayerSkin {
  const active =
    base.skinConfigs[base.skinId] ??
    getPlayerSkinPreset(base.skinId).defaultAppearance
  return {
    skinId: base.skinId,
    skinConfigs: base.skinConfigs,
    globalLyricsMotion: base.globalLyricsMotion,
    globalLyricsBlur: base.globalLyricsBlur,
    globalSpectrumStyle: base.globalSpectrumStyle,
    followAppTheme: active.followAppTheme,
    bgTone: active.bgTone,
    lyricsAlign: active.lyricsAlign,
    lyricsMotion: active.lyricsMotion ?? base.globalLyricsMotion,
    lyricsBlur: active.lyricsBlur ?? base.globalLyricsBlur,
    spectrumStyle: active.spectrumStyle ?? base.globalSpectrumStyle,
  }
}

function buildDefaultState(): PersistedPlayerSkin {
  return projectState({
    skinId: 'classic-vinyl',
    skinConfigs: buildDefaultSkinConfigs(),
    globalLyricsMotion: 'glow',
    globalLyricsBlur: 0.6,
    globalSpectrumStyle: 'hills',
  })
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

    const rawGlobalMotion = parsed.globalLyricsMotion ?? parsed.lyricsMotion
    const rawGlobalBlur = parsed.globalLyricsBlur ?? parsed.lyricsBlur
    const rawGlobalSpectrum = parsed.globalSpectrumStyle ?? parsed.spectrumStyle

    return projectState({
      skinId,
      skinConfigs,
      globalLyricsMotion: isLyricsMotion(rawGlobalMotion)
        ? rawGlobalMotion
        : defaults.globalLyricsMotion,
      globalLyricsBlur:
        typeof rawGlobalBlur === 'number' && Number.isFinite(rawGlobalBlur)
          ? clampBlur(rawGlobalBlur)
          : defaults.globalLyricsBlur,
      globalSpectrumStyle: isSpectrumStyle(rawGlobalSpectrum)
        ? rawGlobalSpectrum
        : defaults.globalSpectrumStyle,
    })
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
  /** 设置全局默认歌词动效（所有未单独覆写的皮肤同步生效）。 */
  setLyricsMotion: (motion: PlayerLyricsMotion) => void
  /** 设置全局默认歌词模糊度（所有未单独覆写的皮肤同步生效）。 */
  setLyricsBlur: (blur: number) => void
  /** 设置全局默认频谱样式（所有未单独覆写的皮肤同步生效）。 */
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

    const nextLyricsMotion =
      'lyricsMotion' in partial
        ? (partial.lyricsMotion ?? null)
        : (base.lyricsMotion ?? null)
    const nextLyricsBlur =
      'lyricsBlur' in partial
        ? partial.lyricsBlur != null
          ? clampBlur(partial.lyricsBlur)
          : null
        : (base.lyricsBlur ?? null)
    const nextSpectrumStyle =
      'spectrumStyle' in partial
        ? (partial.spectrumStyle ?? null)
        : (base.spectrumStyle ?? null)

    const updatedTarget: PerSkinAppearance = {
      followAppTheme: partial.followAppTheme ?? base.followAppTheme,
      bgTone: partial.bgTone ?? base.bgTone,
      lyricsAlign: partial.lyricsAlign ?? base.lyricsAlign,
      lyricsMotion: nextLyricsMotion,
      lyricsBlur: nextLyricsBlur,
      spectrumStyle: nextSpectrumStyle,
    }
    const nextSkinConfigs: SkinAppearanceMap = {
      ...curr.skinConfigs,
      [targetSkinId]: updatedTarget,
    }
    commit(
      projectState({
        skinId: curr.skinId,
        skinConfigs: nextSkinConfigs,
        globalLyricsMotion: curr.globalLyricsMotion,
        globalLyricsBlur: curr.globalLyricsBlur,
        globalSpectrumStyle: curr.globalSpectrumStyle,
      }),
    )
  }

  return {
    ...initial,
    setSkinId: (skinId) => {
      const curr = get()
      commit(
        projectState({
          skinId,
          skinConfigs: curr.skinConfigs,
          globalLyricsMotion: curr.globalLyricsMotion,
          globalLyricsBlur: curr.globalLyricsBlur,
          globalSpectrumStyle: curr.globalSpectrumStyle,
        }),
      )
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
    setLyricsMotion: (globalLyricsMotion) => {
      const curr = get()
      commit(
        projectState({
          skinId: curr.skinId,
          skinConfigs: curr.skinConfigs,
          globalLyricsMotion,
          globalLyricsBlur: curr.globalLyricsBlur,
          globalSpectrumStyle: curr.globalSpectrumStyle,
        }),
      )
    },
    setLyricsBlur: (blur) => {
      const curr = get()
      commit(
        projectState({
          skinId: curr.skinId,
          skinConfigs: curr.skinConfigs,
          globalLyricsMotion: curr.globalLyricsMotion,
          globalLyricsBlur: clampBlur(blur),
          globalSpectrumStyle: curr.globalSpectrumStyle,
        }),
      )
    },
    setSpectrumStyle: (globalSpectrumStyle) => {
      const curr = get()
      commit(
        projectState({
          skinId: curr.skinId,
          skinConfigs: curr.skinConfigs,
          globalLyricsMotion: curr.globalLyricsMotion,
          globalLyricsBlur: curr.globalLyricsBlur,
          globalSpectrumStyle,
        }),
      )
    },
  }
})
