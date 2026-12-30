import type { CSSProperties } from 'react'
import { SKIN_PRESETS, type SkinId } from '../theme/skinStore'
import type { CoverPalette } from './coverPalette'
import { buildLyricsFontStack } from './lyricsFontLoader'
import {
  getPlayerSkinPreset,
  type LyricsFontWeight,
  type PlayerBgTone,
  type PlayerLyricsAlign,
  type PlayerSkinId,
  type PlayerSkinPreset,
} from './playerSkinStore'

/** 复古磁带皮肤固定频谱色板（模块级常量，避免每次派生返回新数组引用触发 Canvas 重建）。 */
const RETRO_TAPE_SPECTRUM_COLORS: [string, string, string] = [
  '#f0a858',
  '#d97a41',
  '#f6cf8a',
]

export interface ResolveImmersiveThemeInput {
  skinId: PlayerSkinId
  appSkinId: SkinId
  followAppTheme: boolean
  bgTone: PlayerBgTone
  lyricsAlign: PlayerLyricsAlign
  lyricsFontFamily: string | null
  lyricsFontWeight: LyricsFontWeight
  palette: CoverPalette
}

export interface ImmersiveTheme {
  activeSkinMeta: PlayerSkinPreset
  isLightSurface: boolean
  pageBackground: string
  fallbackBaseBg: string
  accentColor: string
  accentSoftColor: string
  spectrumColors: [string, string, string]
  effectiveLyricsAlign: PlayerLyricsAlign
  lyricsFontStack: string | undefined
  activeLyricsWeight: number
  inactiveLyricsWeight: number
  fgPrimary: string
  fgSecondary: string
  fgMuted: string
  subtleLineColor: string
  controlTone: 'theme' | 'dark'
  fallbackCoverStyle: CSSProperties
  vinylDiscStyle: CSSProperties
  vinylStaticSheenStyle: CSSProperties
}

/**
 * 根据当前沉浸播放页皮肤、全局应用皮肤与封面动态色板，派生全套主题色阶、表面明暗、背景渐变与频谱色板。
 *
 * # 参数
 * - `input`：播放页皮肤配置与封面动态色板输入
 *
 * # 返回值
 * - `ImmersiveTheme`：沉浸播放页各舞台与控制栏共享的派生视觉令牌
 */
export function resolveImmersiveTheme({
  skinId,
  appSkinId,
  followAppTheme,
  bgTone,
  lyricsAlign,
  lyricsFontFamily,
  lyricsFontWeight,
  palette,
}: ResolveImmersiveThemeInput): ImmersiveTheme {
  const activeSkinMeta = getPlayerSkinPreset(skinId)
  const appSkinMode =
    SKIN_PRESETS.find((item) => item.id === appSkinId)?.mode ?? 'light'

  // 计算当前生效的表面明暗与背景
  const isLightSurface =
    activeSkinMeta.configurable &&
    (followAppTheme ? appSkinMode === 'light' : bgTone === 'light')

  const pageBackground = (() => {
    if (skinId === 'retro-tape') {
      return 'radial-gradient(circle at 26% 32%, rgba(214, 146, 74, 0.24), transparent 52%), linear-gradient(165deg, #211a16 0%, #171310 58%, #100d0b 100%)'
    }
    if (skinId === 'lyric-cinema') {
      return palette.darkBackground
    }
    if (followAppTheme) {
      return 'var(--bg-canvas)'
    }
    return isLightSurface ? palette.lightBackground : palette.darkBackground
  })()

  const accentColor =
    skinId === 'retro-tape'
      ? '#f0a858'
      : followAppTheme
        ? 'var(--accent-primary)'
        : isLightSurface
          ? palette.accentLight
          : palette.accentDark

  const accentSoftColor =
    skinId === 'retro-tape'
      ? 'rgba(240, 168, 88, 0.2)'
      : followAppTheme
        ? 'var(--accent-soft)'
        : isLightSurface
          ? palette.accentSoftLight
          : palette.accentSoftDark

  const spectrumColors: [string, string, string] =
    skinId === 'retro-tape'
      ? RETRO_TAPE_SPECTRUM_COLORS
      : isLightSurface
        ? palette.spectrumLight
        : palette.spectrumDark

  const effectiveLyricsAlign: PlayerLyricsAlign =
    skinId === 'lyric-cinema'
      ? 'center'
      : activeSkinMeta.configurable
        ? lyricsAlign
        : 'left'

  const lyricsFontStack = buildLyricsFontStack(lyricsFontFamily)
  // 激活行较非激活行保持高一档字重以稳住视觉聚焦（常规 500 对应 600/400，与历史默认一致）
  const activeLyricsWeight = Math.min(700, lyricsFontWeight + 100)
  const inactiveLyricsWeight = lyricsFontWeight === 600 ? 500 : 400

  // 浅色柔光 vs 深色沉浸自适应语义色阶（所有底栏与顶栏控件统一透明融底，按需叠加封面主色）
  const fgPrimary = isLightSurface ? '#18202c' : '#f3f6f9'
  const fgSecondary = isLightSurface
    ? 'rgba(24, 32, 44, 0.66)'
    : 'rgba(255, 255, 255, 0.68)'
  const fgMuted = isLightSurface
    ? 'rgba(24, 32, 44, 0.44)'
    : 'rgba(255, 255, 255, 0.44)'
  const subtleLineColor = isLightSurface
    ? 'rgba(24, 32, 44, 0.24)'
    : 'rgba(255, 255, 255, 0.28)'
  const controlTone: 'theme' | 'dark' = isLightSurface ? 'theme' : 'dark'
  const fallbackBaseBg = isLightSurface ? '#f4f5f8' : '#0f1218'

  const fallbackCoverStyle: CSSProperties = {
    background: `radial-gradient(circle at 28% 24%, ${palette.spectrumDark[2]}cc, transparent 58%), linear-gradient(135deg, ${palette.spectrumLight[0]} 0%, ${palette.spectrumLight[1]} 100%)`,
  }

  const [pR, pG, pB] = palette.primary
  const [vinylDeep, vinylMid, vinylRim] = palette.vinylDisc
  // 圆盘固定采用封面色相压暗后的深宝石色阶 + 细腻同心音轨纹路（绝不因浅色封面发白）
  const vinylDiscStyle: CSSProperties = isLightSurface
    ? {
        background: [
          'repeating-radial-gradient(circle at center, rgba(255,255,255,0.08) 0px, rgba(255,255,255,0.015) 1px, rgba(0,0,0,0.16) 2px, transparent 3.4px)',
          `radial-gradient(circle at center, ${vinylDeep} 0%, ${vinylDeep} 46%, ${vinylMid} 74%, ${vinylRim} 96%, ${vinylDeep} 100%)`,
        ].join(', '),
        boxShadow: `inset 0 0 0 1.5px rgba(255, 255, 255, 0.22), inset 0 0 18px rgba(0, 0, 0, 0.34), 0 14px 30px -10px rgba(${pR}, ${pG}, ${pB}, 0.42)`,
      }
    : {
        background: [
          'repeating-radial-gradient(circle at center, rgba(255,255,255,0.06) 0px, transparent 1.2px, rgba(0,0,0,0.34) 2.2px, transparent 3.8px)',
          `radial-gradient(circle at center, #14171f 0%, #171b24 52%, ${vinylDeep} 86%, #11141a 100%)`,
        ].join(', '),
        boxShadow:
          'inset 0 0 0 1px rgba(255, 255, 255, 0.12), inset 0 0 22px rgba(0, 0, 0, 0.55), 0 16px 36px rgba(0, 0, 0, 0.5)',
      }

  // 物理固定光源各向异性拉丝高光（不随唱片旋转，模拟金属/彩胶音轨在顶光下的斜向蝴蝶光泽与高光折射点）
  const vinylStaticSheenStyle: CSSProperties = {
    background: [
      // 主对角宽幅拉丝光泽扇面（左上 ↔ 右下）
      'conic-gradient(from -38deg, rgba(255,255,255,0.42) 0deg, rgba(255,255,255,0.12) 18deg, transparent 48deg, transparent 132deg, rgba(255,255,255,0.08) 160deg, rgba(255,255,255,0.38) 182deg, rgba(255,255,255,0.12) 202deg, transparent 234deg, transparent 318deg, rgba(255,255,255,0.14) 342deg, rgba(255,255,255,0.42) 360deg)',
      // 次对角细锐星芒反光带（形成多个细腻光泽反光点）
      'conic-gradient(from 48deg, transparent 0deg, rgba(255,255,255,0.22) 8deg, transparent 18deg, transparent 172deg, rgba(255,255,255,0.18) 184deg, transparent 196deg, transparent 360deg)',
      // 外缘柔光倒角高光环
      'radial-gradient(circle at 30% 24%, rgba(255,255,255,0.26) 0%, transparent 46%)',
    ].join(', '),
    mixBlendMode: 'screen',
  }

  return {
    activeSkinMeta,
    isLightSurface,
    pageBackground,
    fallbackBaseBg,
    accentColor,
    accentSoftColor,
    spectrumColors,
    effectiveLyricsAlign,
    lyricsFontStack,
    activeLyricsWeight,
    inactiveLyricsWeight,
    fgPrimary,
    fgSecondary,
    fgMuted,
    subtleLineColor,
    controlTone,
    fallbackCoverStyle,
    vinylDiscStyle,
    vinylStaticSheenStyle,
  }
}
