import { FileText, HardDrive, Layers, Sparkles } from 'lucide-react'
import type { components } from '../../api/schema'

export type AssetSaveTarget = components['schemas']['AssetSaveTarget']
export type MetadataSaveStrategy = components['schemas']['MetadataSaveStrategy']
export type SaveCoverScope = components['schemas']['SaveCoverScope']

export interface TagEditTarget {
  id: number
  title?: string
  artist?: string | null
  album?: string | null
}

export interface CustomFieldDraft {
  id: number
  key: string
  value: string
}

export interface TagDictItem {
  id: number
  name: string
  song_count: number
}

export interface EffectiveAssetDestination {
  resolved: 'sidecar' | 'embedded' | 'overlay' | 'blocked'
  label: string
}

export const METADATA_STRATEGY_OPTIONS: readonly {
  id: MetadataSaveStrategy
  label: string
  icon: typeof Layers
}[] = [
  { id: 'overlay', label: '本地覆盖层', icon: Layers },
  { id: 'embedded', label: '写入音频本体', icon: HardDrive },
]

export const ASSET_TARGET_OPTIONS: readonly {
  id: AssetSaveTarget
  label: string
  icon: typeof FileText
}[] = [
  { id: 'sidecar', label: '外置 Sidecar', icon: FileText },
  { id: 'follow', label: '智能跟随', icon: Sparkles },
  { id: 'embedded', label: '写入本体', icon: HardDrive },
  { id: 'overlay', label: '本地覆盖层', icon: Layers },
]

export const LYRICS_FORMAT_OPTIONS: readonly {
  value: string
  label: string
}[] = [
  { value: 'auto', label: '自动识别格式' },
  { value: 'lrc', label: '.lrc（标准时间轴）' },
  { value: 'ttml', label: '.ttml（Apple 逐字）' },
  { value: 'qrc', label: '.qrc（QQ 逐字）' },
  { value: 'yrc', label: '.yrc（网易云逐字）' },
  { value: 'eslrc', label: '.eslrc（增强逐字）' },
  { value: 'txt', label: '.txt（纯文本）' },
]

/**
 * 格式化基础元数据当前来源文案。
 *
 * # 参数
 * - `hasOverlay`：是否存在尚未写回音频本体的 SQLite 覆盖层
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatMetadataSourceLabel(hasOverlay?: boolean): string {
  return hasOverlay ? '本地覆盖层（待同步）' : '音频内嵌'
}

/**
 * 格式化封面当前来源文案。
 *
 * # 参数
 * - `kind`：后端返回的封面 `source_kind`
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatArtworkSourceLabel(kind?: string | null): string {
  switch (kind) {
    case 'sidecar':
      return '外置 Sidecar'
    case 'embedded':
      return '音频内嵌'
    case 'overlay':
      return '本地覆盖层'
    default:
      return '暂无封面'
  }
}

/**
 * 格式化歌词当前来源文案。
 *
 * # 参数
 * - `kind`：后端返回的 `lyrics_source_kind`
 * - `fmt`：可选歌词格式扩展名
 *
 * # 返回值
 * - `string`：面向用户的来源标签
 */
export function formatLyricsSourceLabel(
  kind?: string | null,
  fmt?: string | null,
): string {
  const fmtBadge = fmt ? ` · .${fmt}` : ''
  switch (kind) {
    case 'sidecar':
      return `外置 Sidecar${fmtBadge}`
    case 'embedded':
      return `音频内嵌${fmtBadge}`
    case 'overlay':
      return `本地覆盖层${fmtBadge}`
    case 'provider':
      return `在线缓存${fmtBadge}`
    default:
      return '暂无歌词'
  }
}

/**
 * 依据所选策略、当前来源与只读状态推导封面/歌词的实际落盘目标与提示文案。
 *
 * # 参数
 * - `strategy`：当前选中的保存策略
 * - `currentSourceKind`：当前资产来源类型
 * - `readOnly`：所在曲库是否处于只读保护
 *
 * # 返回值
 * - `{ resolved: 'sidecar' | 'embedded' | 'overlay' | 'blocked'; label: string }`
 */
export function resolveEffectiveAssetDestination(
  strategy: AssetSaveTarget,
  currentSourceKind: string | null | undefined,
  readOnly: boolean,
): EffectiveAssetDestination {
  if (strategy === 'overlay') {
    return { resolved: 'overlay', label: '本地覆盖层（不修改原曲库）' }
  }
  if (strategy === 'embedded') {
    if (readOnly) {
      return {
        resolved: 'blocked',
        label: '只读曲库拦截（请切换外置 / 智能跟随 / 覆盖层）',
      }
    }
    return { resolved: 'embedded', label: '原子写回音频本体' }
  }
  if (strategy === 'sidecar') {
    if (readOnly) {
      return {
        resolved: 'overlay',
        label: '只读曲库自动回落 → 本地覆盖层',
      }
    }
    return { resolved: 'sidecar', label: '外置 Sidecar 文件' }
  }
  // follow
  const preferred =
    currentSourceKind === 'embedded'
      ? 'embedded'
      : currentSourceKind === 'overlay'
        ? 'overlay'
        : 'sidecar'
  if (preferred === 'overlay') {
    return { resolved: 'overlay', label: '智能跟随 → 本地覆盖层' }
  }
  if (readOnly) {
    return {
      resolved: 'overlay',
      label: '智能跟随（只读自动回落）→ 本地覆盖层',
    }
  }
  return preferred === 'embedded'
    ? { resolved: 'embedded', label: '智能跟随 → 音频内嵌' }
    : { resolved: 'sidecar', label: '智能跟随 → 外置 Sidecar' }
}

/**
 * 推导基础元数据本次保存的实际落盘文案。
 *
 * # 参数
 * - `strategy`：当前选中的基础元数据策略
 * - `readOnly`：所在曲库是否处于只读保护
 *
 * # 返回值
 * - `string`：落盘说明
 */
export function resolveEffectiveMetadataDestination(
  strategy: MetadataSaveStrategy,
  readOnly: boolean,
): string {
  if (strategy === 'overlay') {
    return '写入 SQLite 本地覆盖层（毫秒级、不改原文件，可随时批量写回）'
  }
  if (readOnly) {
    return '只读曲库自动安全回落 → 本地覆盖层（零修改原音频）'
  }
  return '原子写回音频本体（临时文件 → 回读校验 → 原子替换）'
}

/**
 * 规范化用户输入的自定义标签文本（去除前导 `#`、统一层级分隔符 `/` 并清理空白段）。
 *
 * # 参数
 * - `raw`：原始输入文本
 *
 * # 返回值
 * - `string`：规范化后的标签名（若无效则为空字符串）
 */
export function normalizeSongTagDraft(raw: string): string {
  return raw
    .trim()
    .replace(/^#+/, '')
    .replace(/\\/g, '/')
    .split('/')
    .map((s) => s.trim())
    .filter(Boolean)
    .join('/')
}
