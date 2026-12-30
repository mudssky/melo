import { create } from 'zustand'
import { fetchUserPreference, saveUserPreference } from '../../api/client'

/** 沉浸播放页内置皮肤 ID（后续支持平滑扩展新皮肤）。 */
export type PlayerSkinId =
  'classic-vinyl' | 'album-aurora' | 'lyric-cinema' | 'retro-tape'

/** 播放页封面取色背景基调。 */
export type PlayerBgTone = 'light' | 'dark'

/** 封面与歌词版式对齐。 */
export type PlayerLyricsAlign = 'left' | 'center'

/** 歌词高亮动效风格（逐字轻盈渐变 / 逐字微弹 / 柔光渐显 / 简约）。 */
export type PlayerLyricsMotion = 'glow' | 'bounce' | 'fade' | 'simple'

/** 歌词字重选项（400 轻盈 / 500 常规 / 600 醒目）。 */
export type LyricsFontWeight = 400 | 500 | 600

export interface LyricsFontWeightOption {
  value: LyricsFontWeight
  label: string
}

export const LYRICS_FONT_WEIGHT_OPTIONS: readonly LyricsFontWeightOption[] = [
  { value: 400, label: '轻盈' },
  { value: 500, label: '常规' },
  { value: 600, label: '醒目' },
] as const

export const DEFAULT_LYRICS_FONT_WEIGHT: LyricsFontWeight = 500

/** 沉浸播放页歌词基准字号约束（px，默认 17px 与既有基准一致）。 */
export const LYRICS_FONT_SIZE_MIN = 14
export const LYRICS_FONT_SIZE_MAX = 24
export const DEFAULT_LYRICS_FONT_SIZE = 17

/** 歌词专用字体选择（支持「跟随默认」「系统字体」「服务端 BlobStore 自定义字体」三种来源）。 */
export interface LyricsFontSelection {
  /** 生效 CSS 字体族名（`null` 表示跟随界面默认字体）。 */
  family: string | null
  /** 人类可读字体名称（如 `霞鹜文楷`，缺省回退 `family`）。 */
  label: string | null
  /** 若来自服务端 `BlobStore` 自定义字体，记录其 ID 供动态鉴权加载；系统字体为 `null`。 */
  customFontId: number | null
}

export const DEFAULT_LYRICS_FONT: LyricsFontSelection = {
  family: null,
  label: null,
  customFontId: null,
}

/** 实时音频频谱样式（对齐 5 档可视化）。 */
export type SpectrumStyle = 'none' | 'bars' | 'wave' | 'fine-bars' | 'hills'

/** 频谱高度设置：`'auto'` 按当前窗口高度自适应，`number` 为手动固定像素（`36..=280`）。 */
export type SpectrumHeightSetting = 'auto' | number

/** 频谱高度约束（px）：手动模式范围 36..=280px；默认 `'auto'` 随窗口高度平滑自适应。 */
export const SPECTRUM_HEIGHT_MIN = 36
export const SPECTRUM_HEIGHT_MAX = 280
export const SPECTRUM_ADAPTIVE_MIN = 88
export const SPECTRUM_ADAPTIVE_MAX = 188
export const SPECTRUM_ADAPTIVE_VH_RATIO = 0.16
export const SPECTRUM_ADAPTIVE_CSS_HEIGHT = 'clamp(88px, 16dvh, 188px)'
export const DEFAULT_SPECTRUM_HEIGHT: SpectrumHeightSetting = 'auto'

/**
 * 按窗口高度计算自适应档的实际频谱像素高度（与 `clamp(88px, 16dvh, 188px)` 保持一致）。
 *
 * # 参数
 * - `viewportHeight`：当前视口高度（px）
 *
 * # 返回值
 * - `number`：解析后的频谱高度（`88..=188` px）
 */
export function resolveAdaptiveSpectrumHeight(viewportHeight: number): number {
  if (!Number.isFinite(viewportHeight) || viewportHeight <= 0) {
    return 120
  }
  return Math.max(
    SPECTRUM_ADAPTIVE_MIN,
    Math.min(
      SPECTRUM_ADAPTIVE_MAX,
      Math.round(viewportHeight * SPECTRUM_ADAPTIVE_VH_RATIO),
    ),
  )
}

/** 频谱跳动幅度（灵敏度倍率）：默认 1.0（100%）自然舒展，高档走峰谷塑形 + 软限幅防平顶，最高 1.6（160%）。 */
export const SPECTRUM_INTENSITY_MIN = 0.3
export const SPECTRUM_INTENSITY_MAX = 1.6
export const DEFAULT_SPECTRUM_INTENSITY = 1.0

/** 频谱整体视觉透明度：默认 0.70（70%）温润融底，范围 0.2..=1.0。 */
export const SPECTRUM_OPACITY_MIN = 0.2
export const SPECTRUM_OPACITY_MAX = 1.0
export const DEFAULT_SPECTRUM_OPACITY = 0.7

/**
 * 跟随具体皮肤独立记忆的配置：
 * - `followAppTheme` / `bgTone` / `lyricsAlign`：单皮肤固有舞台外观；
 * - 其余字段均为可选单皮肤覆写，为 `null` 或缺省时自动继承全局默认。
 */
export interface PerSkinAppearance {
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  /** 覆写全局歌词动效（`null`/`undefined` 表示跟随全局）。 */
  lyricsMotion?: PlayerLyricsMotion | null
  /** 覆写全局歌词模糊度（`0..=4` px，`null`/`undefined` 表示跟随全局）。 */
  lyricsBlur?: number | null
  /** 覆写全局歌词专用字体（`null`/`undefined` 表示跟随全局；对象内 `family: null` 表示单皮肤显式回到默认字体）。 */
  lyricsFontOverride?: LyricsFontSelection | null
  /** 覆写全局歌词字重（`400`/`500`/`600`，`null`/`undefined` 表示跟随全局）。 */
  lyricsFontWeight?: LyricsFontWeight | null
  /** 覆写全局沉浸页歌词基准字号（`14..=24` px，`null`/`undefined` 表示跟随全局）。 */
  lyricsFontSize?: number | null
  /** 覆写全局频谱样式（`null`/`undefined` 表示跟随全局）。 */
  spectrumStyle?: SpectrumStyle | null
  /** 覆写全局频谱高度（`'auto'` 或 `36..=280` px，`null`/`undefined` 表示跟随全局）。 */
  spectrumHeight?: SpectrumHeightSetting | null
  /** 覆写全局频谱跳动幅度（`0.3..=1.6`，`null`/`undefined` 表示跟随全局）。 */
  spectrumIntensity?: number | null
  /** 覆写全局频谱透明度（`0.2..=1.0`，`null`/`undefined` 表示跟随全局）。 */
  spectrumOpacity?: number | null
}

export interface PlayerSkinPreset {
  id: PlayerSkinId
  name: string
  tagline: string
  /** 是否开放背景浅深与版式定制（所有皮肤均可通过编辑入口覆写歌词动效、字体、模糊度与频谱）。 */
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
      lyricsFontOverride: null,
      lyricsFontWeight: null,
      lyricsFontSize: null,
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
      lyricsFontOverride: null,
      lyricsFontWeight: null,
      lyricsFontSize: null,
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
      lyricsFontOverride: null,
      lyricsFontWeight: null,
      lyricsFontSize: null,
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
      lyricsFontOverride: null,
      lyricsFontWeight: null,
      lyricsFontSize: null,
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

export function getLyricsFontDisplayName(
  font: LyricsFontSelection | null | undefined,
): string {
  if (!font?.family) return '跟随界面默认'
  return font.label?.trim() || font.family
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

/** 统计单款皮肤相对于全局默认所启用的覆写项数量（歌词动效/模糊度/字体/字重/字号/频谱）。 */
export function countSkinOverrides(config: PerSkinAppearance): number {
  let count = 0
  if (config.lyricsMotion != null) count += 1
  if (config.lyricsBlur != null) count += 1
  if (config.lyricsFontOverride != null) count += 1
  if (config.lyricsFontWeight != null) count += 1
  if (config.lyricsFontSize != null) count += 1
  if (config.spectrumStyle != null) count += 1
  if (config.spectrumHeight != null) count += 1
  if (config.spectrumIntensity != null) count += 1
  if (config.spectrumOpacity != null) count += 1
  return count
}

const STORAGE_KEY = 'melo.v2.playerSkin'
const SERVER_PREF_NAMESPACE = 'player_skin'

export type SkinAppearanceMap = Record<PlayerSkinId, PerSkinAppearance>

/**
 * 持久化数据结构：
 * - `global*`：跨全部皮肤共享的全局默认表现；
 * - `skinConfigs`：按皮肤独立记忆的固有外观与可选单皮肤覆写；
 * - 其余扁平字段为当前激活皮肤解析后的最终生效值（单皮肤覆写优先，缺省继承全局默认），供 `ImmersivePlayer` 等组件直接订阅。
 */
export interface PersistedPlayerSkin {
  skinId: PlayerSkinId
  skinConfigs: SkinAppearanceMap
  globalLyricsMotion: PlayerLyricsMotion
  globalLyricsBlur: number
  globalLyricsFont: LyricsFontSelection
  globalLyricsFontWeight: LyricsFontWeight
  globalLyricsFontSize: number
  globalSpectrumStyle: SpectrumStyle
  globalSpectrumHeight: SpectrumHeightSetting
  globalSpectrumIntensity: number
  globalSpectrumOpacity: number
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  lyricsMotion: PlayerLyricsMotion
  lyricsBlur: number
  lyricsFontFamily: string | null
  lyricsFontLabel: string | null
  lyricsFontId: number | null
  lyricsFontWeight: LyricsFontWeight
  lyricsFontSize: number
  spectrumStyle: SpectrumStyle
  spectrumHeight: SpectrumHeightSetting
  spectrumIntensity: number
  spectrumOpacity: number
}

function isLyricsMotion(val: unknown): val is PlayerLyricsMotion {
  return (
    val === 'glow' || val === 'bounce' || val === 'fade' || val === 'simple'
  )
}

function isLyricsFontWeight(val: unknown): val is LyricsFontWeight {
  return val === 400 || val === 500 || val === 600
}

function isSpectrumStyle(val: unknown): val is SpectrumStyle {
  return SPECTRUM_STYLE_OPTIONS.some((s) => s.id === val)
}

function clampBlur(val: number): number {
  return Math.max(0, Math.min(4, Math.round(val * 10) / 10))
}

function clampLyricsFontSize(val: number): number {
  return Math.max(
    LYRICS_FONT_SIZE_MIN,
    Math.min(LYRICS_FONT_SIZE_MAX, Math.round(val)),
  )
}

function clampSpectrumHeight(val: number): number {
  return Math.max(
    SPECTRUM_HEIGHT_MIN,
    Math.min(SPECTRUM_HEIGHT_MAX, Math.round(val)),
  )
}

function sanitizeSpectrumHeight(val: unknown): SpectrumHeightSetting | null {
  if (val === 'auto') return 'auto'
  if (typeof val === 'number' && Number.isFinite(val)) {
    return clampSpectrumHeight(val)
  }
  return null
}

function clampSpectrumIntensity(val: number): number {
  return Math.max(
    SPECTRUM_INTENSITY_MIN,
    Math.min(SPECTRUM_INTENSITY_MAX, Math.round(val * 100) / 100),
  )
}

function clampSpectrumOpacity(val: number): number {
  return Math.max(
    SPECTRUM_OPACITY_MIN,
    Math.min(SPECTRUM_OPACITY_MAX, Math.round(val * 100) / 100),
  )
}

function sanitizeFontSelection(raw: unknown): LyricsFontSelection | null {
  if (!raw || typeof raw !== 'object') return null
  const candidate = raw as Partial<LyricsFontSelection>
  const family =
    typeof candidate.family === 'string' && candidate.family.trim().length > 0
      ? candidate.family.trim().slice(0, 120)
      : null
  const label =
    family && typeof candidate.label === 'string' && candidate.label.trim()
      ? candidate.label.trim().slice(0, 80)
      : family
  const customFontId =
    family &&
    typeof candidate.customFontId === 'number' &&
    Number.isInteger(candidate.customFontId) &&
    candidate.customFontId > 0
      ? candidate.customFontId
      : null
  return { family, label, customFontId }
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
    lyricsFontOverride:
      raw?.lyricsFontOverride !== undefined
        ? sanitizeFontSelection(raw.lyricsFontOverride)
        : null,
    lyricsFontWeight: isLyricsFontWeight(raw?.lyricsFontWeight)
      ? raw.lyricsFontWeight
      : null,
    lyricsFontSize:
      typeof raw?.lyricsFontSize === 'number' &&
      Number.isFinite(raw.lyricsFontSize)
        ? clampLyricsFontSize(raw.lyricsFontSize)
        : null,
    spectrumStyle: isSpectrumStyle(raw?.spectrumStyle)
      ? raw.spectrumStyle
      : null,
    spectrumHeight: sanitizeSpectrumHeight(raw?.spectrumHeight),
    spectrumIntensity:
      typeof raw?.spectrumIntensity === 'number' &&
      Number.isFinite(raw.spectrumIntensity)
        ? clampSpectrumIntensity(raw.spectrumIntensity)
        : null,
    spectrumOpacity:
      typeof raw?.spectrumOpacity === 'number' &&
      Number.isFinite(raw.spectrumOpacity)
        ? clampSpectrumOpacity(raw.spectrumOpacity)
        : null,
  }
}

function projectState(base: {
  skinId: PlayerSkinId
  skinConfigs: SkinAppearanceMap
  globalLyricsMotion: PlayerLyricsMotion
  globalLyricsBlur: number
  globalLyricsFont: LyricsFontSelection
  globalLyricsFontWeight: LyricsFontWeight
  globalLyricsFontSize: number
  globalSpectrumStyle: SpectrumStyle
  globalSpectrumHeight: SpectrumHeightSetting
  globalSpectrumIntensity: number
  globalSpectrumOpacity: number
}): PersistedPlayerSkin {
  const active =
    base.skinConfigs[base.skinId] ??
    getPlayerSkinPreset(base.skinId).defaultAppearance
  const resolvedFont = active.lyricsFontOverride ?? base.globalLyricsFont
  return {
    skinId: base.skinId,
    skinConfigs: base.skinConfigs,
    globalLyricsMotion: base.globalLyricsMotion,
    globalLyricsBlur: base.globalLyricsBlur,
    globalLyricsFont: base.globalLyricsFont,
    globalLyricsFontWeight: base.globalLyricsFontWeight,
    globalLyricsFontSize: base.globalLyricsFontSize,
    globalSpectrumStyle: base.globalSpectrumStyle,
    globalSpectrumHeight: base.globalSpectrumHeight,
    globalSpectrumIntensity: base.globalSpectrumIntensity,
    globalSpectrumOpacity: base.globalSpectrumOpacity,
    followAppTheme: active.followAppTheme,
    bgTone: active.bgTone,
    lyricsAlign: active.lyricsAlign,
    lyricsMotion: active.lyricsMotion ?? base.globalLyricsMotion,
    lyricsBlur: active.lyricsBlur ?? base.globalLyricsBlur,
    lyricsFontFamily: resolvedFont.family,
    lyricsFontLabel: resolvedFont.label,
    lyricsFontId: resolvedFont.customFontId,
    lyricsFontWeight: active.lyricsFontWeight ?? base.globalLyricsFontWeight,
    lyricsFontSize: active.lyricsFontSize ?? base.globalLyricsFontSize,
    spectrumStyle: active.spectrumStyle ?? base.globalSpectrumStyle,
    spectrumHeight: active.spectrumHeight ?? base.globalSpectrumHeight,
    spectrumIntensity: active.spectrumIntensity ?? base.globalSpectrumIntensity,
    spectrumOpacity: active.spectrumOpacity ?? base.globalSpectrumOpacity,
  }
}

export function buildDefaultPlayerSkinState(): PersistedPlayerSkin {
  return projectState({
    skinId: 'classic-vinyl',
    skinConfigs: buildDefaultSkinConfigs(),
    globalLyricsMotion: 'glow',
    globalLyricsBlur: 0.6,
    globalLyricsFont: { ...DEFAULT_LYRICS_FONT },
    globalLyricsFontWeight: DEFAULT_LYRICS_FONT_WEIGHT,
    globalLyricsFontSize: DEFAULT_LYRICS_FONT_SIZE,
    globalSpectrumStyle: 'hills',
    globalSpectrumHeight: DEFAULT_SPECTRUM_HEIGHT,
    globalSpectrumIntensity: DEFAULT_SPECTRUM_INTENSITY,
    globalSpectrumOpacity: DEFAULT_SPECTRUM_OPACITY,
  })
}

/**
 * 将来自 `localStorage` 或服务端 `/api/user/preferences/player_skin` 的原始 JSON 对象安全规整为合法状态快照。
 *
 * # 参数
 * - `parsed`：原始部分配置对象
 *
 * # 返回值
 * - `PersistedPlayerSkin`：完整且经过钳位校验的皮肤状态
 */
export function parsePersistedPlayerSkin(
  parsed: Partial<PersistedPlayerSkin> | null | undefined,
): PersistedPlayerSkin {
  const defaults = buildDefaultPlayerSkinState()
  if (!parsed || typeof parsed !== 'object') return defaults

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
  const rawGlobalFont =
    sanitizeFontSelection(parsed.globalLyricsFont) ??
    (parsed.lyricsFontFamily
      ? sanitizeFontSelection({
          family: parsed.lyricsFontFamily,
          label: parsed.lyricsFontLabel,
          customFontId: parsed.lyricsFontId,
        })
      : null)
  const rawGlobalWeight =
    parsed.globalLyricsFontWeight ?? parsed.lyricsFontWeight
  const rawGlobalSize = parsed.globalLyricsFontSize ?? parsed.lyricsFontSize
  const rawGlobalSpectrum = parsed.globalSpectrumStyle ?? parsed.spectrumStyle
  const rawGlobalHeight = parsed.globalSpectrumHeight ?? parsed.spectrumHeight
  const rawGlobalIntensity =
    parsed.globalSpectrumIntensity ?? parsed.spectrumIntensity
  const rawGlobalOpacity =
    parsed.globalSpectrumOpacity ?? parsed.spectrumOpacity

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
    globalLyricsFont: rawGlobalFont ?? defaults.globalLyricsFont,
    globalLyricsFontWeight: isLyricsFontWeight(rawGlobalWeight)
      ? rawGlobalWeight
      : defaults.globalLyricsFontWeight,
    globalLyricsFontSize:
      typeof rawGlobalSize === 'number' && Number.isFinite(rawGlobalSize)
        ? clampLyricsFontSize(rawGlobalSize)
        : defaults.globalLyricsFontSize,
    globalSpectrumStyle: isSpectrumStyle(rawGlobalSpectrum)
      ? rawGlobalSpectrum
      : defaults.globalSpectrumStyle,
    globalSpectrumHeight:
      sanitizeSpectrumHeight(rawGlobalHeight) ?? defaults.globalSpectrumHeight,
    globalSpectrumIntensity:
      typeof rawGlobalIntensity === 'number' &&
      Number.isFinite(rawGlobalIntensity)
        ? clampSpectrumIntensity(rawGlobalIntensity)
        : defaults.globalSpectrumIntensity,
    globalSpectrumOpacity:
      typeof rawGlobalOpacity === 'number' && Number.isFinite(rawGlobalOpacity)
        ? clampSpectrumOpacity(rawGlobalOpacity)
        : defaults.globalSpectrumOpacity,
  })
}

function loadPersisted(): PersistedPlayerSkin {
  const defaults = buildDefaultPlayerSkinState()
  if (typeof window === 'undefined') return defaults
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY)
    if (!raw) return defaults
    const parsed = JSON.parse(raw) as Partial<PersistedPlayerSkin>
    return parsePersistedPlayerSkin(parsed)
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

let serverSyncEnabled = false
let serverSyncTimer: number | null = null

function scheduleServerPush(next: PersistedPlayerSkin): void {
  if (!serverSyncEnabled || typeof window === 'undefined') return
  if (serverSyncTimer != null) {
    window.clearTimeout(serverSyncTimer)
  }
  serverSyncTimer = window.setTimeout(() => {
    serverSyncTimer = null
    void saveUserPreference(
      SERVER_PREF_NAMESPACE,
      next as unknown as Record<string, unknown>,
    ).catch(() => {
      // 离线或服务端未就绪时保留 localStorage 本地副本，不打断用户交互
    })
  }, 450)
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
  /** 设置全局默认歌词专用字体（系统字体 / 服务端自定义字体 / 跟随界面默认）。 */
  setLyricsFont: (font: LyricsFontSelection) => void
  /** 设置全局默认歌词字重（`400` / `500` / `600`）。 */
  setLyricsFontWeight: (weight: LyricsFontWeight) => void
  /** 设置全局默认沉浸页歌词基准字号（`14..=24` px）。 */
  setLyricsFontSize: (size: number) => void
  /** 删除某款自定义字体后，清理全局与各皮肤中对该字体 ID 的失效引用。 */
  clearCustomFontReference: (fontId: number) => void
  /** 设置全局默认频谱样式（所有未单独覆写的皮肤同步生效）。 */
  setSpectrumStyle: (style: SpectrumStyle) => void
  /** 设置全局默认频谱高度（`'auto'` 自适应或 `36..=280` px）。 */
  setSpectrumHeight: (height: SpectrumHeightSetting) => void
  /** 设置全局默认频谱跳动幅度（`0.3..=1.6`）。 */
  setSpectrumIntensity: (intensity: number) => void
  /** 设置全局默认频谱透明度（`0.2..=1.0`）。 */
  setSpectrumOpacity: (opacity: number) => void
  /** 将全局频谱高度、幅度与透明度恢复为默认克制值。 */
  resetGlobalSpectrumTuning: () => void
  /** 从服务端拉取并同步 `player_skin` 跨端偏好；若服务端尚未保存则将本地偏好上行同步一次。 */
  syncFromServer: () => Promise<void>
}

const initial = loadPersisted()

export const usePlayerSkinStore = create<PlayerSkinStoreState>((set, get) => {
  const commit = (next: PersistedPlayerSkin, pushToServer = true) => {
    set(next)
    savePersisted(next)
    if (pushToServer) {
      scheduleServerPush(next)
    }
  }

  const projectFromCurrent = (
    overrides: Partial<{
      skinId: PlayerSkinId
      skinConfigs: SkinAppearanceMap
      globalLyricsMotion: PlayerLyricsMotion
      globalLyricsBlur: number
      globalLyricsFont: LyricsFontSelection
      globalLyricsFontWeight: LyricsFontWeight
      globalLyricsFontSize: number
      globalSpectrumStyle: SpectrumStyle
      globalSpectrumHeight: SpectrumHeightSetting
      globalSpectrumIntensity: number
      globalSpectrumOpacity: number
    }>,
  ) => {
    const curr = get()
    commit(
      projectState({
        skinId: overrides.skinId ?? curr.skinId,
        skinConfigs: overrides.skinConfigs ?? curr.skinConfigs,
        globalLyricsMotion:
          overrides.globalLyricsMotion ?? curr.globalLyricsMotion,
        globalLyricsBlur: overrides.globalLyricsBlur ?? curr.globalLyricsBlur,
        globalLyricsFont: overrides.globalLyricsFont ?? curr.globalLyricsFont,
        globalLyricsFontWeight:
          overrides.globalLyricsFontWeight ?? curr.globalLyricsFontWeight,
        globalLyricsFontSize:
          overrides.globalLyricsFontSize ?? curr.globalLyricsFontSize,
        globalSpectrumStyle:
          overrides.globalSpectrumStyle ?? curr.globalSpectrumStyle,
        globalSpectrumHeight:
          overrides.globalSpectrumHeight ?? curr.globalSpectrumHeight,
        globalSpectrumIntensity:
          overrides.globalSpectrumIntensity ?? curr.globalSpectrumIntensity,
        globalSpectrumOpacity:
          overrides.globalSpectrumOpacity ?? curr.globalSpectrumOpacity,
      }),
    )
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
    const nextLyricsFontOverride =
      'lyricsFontOverride' in partial
        ? partial.lyricsFontOverride != null
          ? sanitizeFontSelection(partial.lyricsFontOverride)
          : null
        : (base.lyricsFontOverride ?? null)
    const nextLyricsFontWeight =
      'lyricsFontWeight' in partial
        ? isLyricsFontWeight(partial.lyricsFontWeight)
          ? partial.lyricsFontWeight
          : null
        : (base.lyricsFontWeight ?? null)
    const nextLyricsFontSize =
      'lyricsFontSize' in partial
        ? partial.lyricsFontSize != null
          ? clampLyricsFontSize(partial.lyricsFontSize)
          : null
        : (base.lyricsFontSize ?? null)
    const nextSpectrumStyle =
      'spectrumStyle' in partial
        ? (partial.spectrumStyle ?? null)
        : (base.spectrumStyle ?? null)
    const nextSpectrumHeight =
      'spectrumHeight' in partial
        ? partial.spectrumHeight != null
          ? (sanitizeSpectrumHeight(partial.spectrumHeight) ?? null)
          : null
        : (base.spectrumHeight ?? null)
    const nextSpectrumIntensity =
      'spectrumIntensity' in partial
        ? partial.spectrumIntensity != null
          ? clampSpectrumIntensity(partial.spectrumIntensity)
          : null
        : (base.spectrumIntensity ?? null)
    const nextSpectrumOpacity =
      'spectrumOpacity' in partial
        ? partial.spectrumOpacity != null
          ? clampSpectrumOpacity(partial.spectrumOpacity)
          : null
        : (base.spectrumOpacity ?? null)

    const updatedTarget: PerSkinAppearance = {
      followAppTheme: partial.followAppTheme ?? base.followAppTheme,
      bgTone: partial.bgTone ?? base.bgTone,
      lyricsAlign: partial.lyricsAlign ?? base.lyricsAlign,
      lyricsMotion: nextLyricsMotion,
      lyricsBlur: nextLyricsBlur,
      lyricsFontOverride: nextLyricsFontOverride,
      lyricsFontWeight: nextLyricsFontWeight,
      lyricsFontSize: nextLyricsFontSize,
      spectrumStyle: nextSpectrumStyle,
      spectrumHeight: nextSpectrumHeight,
      spectrumIntensity: nextSpectrumIntensity,
      spectrumOpacity: nextSpectrumOpacity,
    }
    const nextSkinConfigs: SkinAppearanceMap = {
      ...curr.skinConfigs,
      [targetSkinId]: updatedTarget,
    }
    projectFromCurrent({ skinConfigs: nextSkinConfigs })
  }

  return {
    ...initial,
    setSkinId: (skinId) => projectFromCurrent({ skinId }),
    setFollowAppTheme: (followAppTheme) =>
      updateAppearanceFor(get().skinId, { followAppTheme }),
    setBgTone: (bgTone) => updateAppearanceFor(get().skinId, { bgTone }),
    setLyricsAlign: (lyricsAlign) =>
      updateAppearanceFor(get().skinId, { lyricsAlign }),
    updateSkinAppearance: (targetSkinId, partial) =>
      updateAppearanceFor(targetSkinId, partial),
    resetSkinConfig: (targetSkinId) => {
      const preset = getPlayerSkinPreset(targetSkinId)
      updateAppearanceFor(targetSkinId, {
        ...preset.defaultAppearance,
        lyricsFontOverride: null,
        lyricsFontWeight: null,
        lyricsFontSize: null,
        spectrumHeight: null,
        spectrumIntensity: null,
        spectrumOpacity: null,
      })
    },
    setLyricsMotion: (globalLyricsMotion) =>
      projectFromCurrent({ globalLyricsMotion }),
    setLyricsBlur: (blur) =>
      projectFromCurrent({ globalLyricsBlur: clampBlur(blur) }),
    setLyricsFont: (font) =>
      projectFromCurrent({
        globalLyricsFont: sanitizeFontSelection(font) ?? {
          ...DEFAULT_LYRICS_FONT,
        },
      }),
    setLyricsFontWeight: (weight) =>
      projectFromCurrent({
        globalLyricsFontWeight: isLyricsFontWeight(weight)
          ? weight
          : DEFAULT_LYRICS_FONT_WEIGHT,
      }),
    setLyricsFontSize: (size) =>
      projectFromCurrent({
        globalLyricsFontSize: clampLyricsFontSize(size),
      }),
    clearCustomFontReference: (fontId) => {
      const curr = get()
      let changed = false
      let nextGlobalFont = curr.globalLyricsFont
      if (curr.globalLyricsFont.customFontId === fontId) {
        changed = true
        nextGlobalFont = { ...DEFAULT_LYRICS_FONT }
      }
      const nextSkinConfigs: SkinAppearanceMap = { ...curr.skinConfigs }
      for (const preset of PLAYER_SKINS) {
        const cfg = nextSkinConfigs[preset.id]
        if (cfg?.lyricsFontOverride?.customFontId === fontId) {
          changed = true
          nextSkinConfigs[preset.id] = {
            ...cfg,
            lyricsFontOverride: null,
          }
        }
      }
      if (changed) {
        projectFromCurrent({
          globalLyricsFont: nextGlobalFont,
          skinConfigs: nextSkinConfigs,
        })
      }
    },
    setSpectrumStyle: (globalSpectrumStyle) =>
      projectFromCurrent({ globalSpectrumStyle }),
    setSpectrumHeight: (height) =>
      projectFromCurrent({
        globalSpectrumHeight:
          sanitizeSpectrumHeight(height) ?? DEFAULT_SPECTRUM_HEIGHT,
      }),
    setSpectrumIntensity: (intensity) =>
      projectFromCurrent({
        globalSpectrumIntensity: clampSpectrumIntensity(intensity),
      }),
    setSpectrumOpacity: (opacity) =>
      projectFromCurrent({
        globalSpectrumOpacity: clampSpectrumOpacity(opacity),
      }),
    resetGlobalSpectrumTuning: () =>
      projectFromCurrent({
        globalSpectrumHeight: DEFAULT_SPECTRUM_HEIGHT,
        globalSpectrumIntensity: DEFAULT_SPECTRUM_INTENSITY,
        globalSpectrumOpacity: DEFAULT_SPECTRUM_OPACITY,
      }),
    syncFromServer: async () => {
      serverSyncEnabled = true
      try {
        const remote = await fetchUserPreference(SERVER_PREF_NAMESPACE)
        if (remote) {
          const merged = parsePersistedPlayerSkin(
            remote as Partial<PersistedPlayerSkin>,
          )
          commit(merged, false)
        } else {
          // 服务端尚无快照时，将当前本地外观偏好作为初始基线上行持久化一次
          const curr = get()
          const snapshot = projectState({
            skinId: curr.skinId,
            skinConfigs: curr.skinConfigs,
            globalLyricsMotion: curr.globalLyricsMotion,
            globalLyricsBlur: curr.globalLyricsBlur,
            globalLyricsFont: curr.globalLyricsFont,
            globalLyricsFontWeight: curr.globalLyricsFontWeight,
            globalLyricsFontSize: curr.globalLyricsFontSize,
            globalSpectrumStyle: curr.globalSpectrumStyle,
            globalSpectrumHeight: curr.globalSpectrumHeight,
            globalSpectrumIntensity: curr.globalSpectrumIntensity,
            globalSpectrumOpacity: curr.globalSpectrumOpacity,
          })
          await saveUserPreference(
            SERVER_PREF_NAMESPACE,
            snapshot as unknown as Record<string, unknown>,
          ).catch(() => {})
        }
      } catch {
        // 离线或尚未鉴权时保持本地缓存
      }
    },
  }
})
