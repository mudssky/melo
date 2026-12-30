import type { components } from '../../api/schema'

export type FingerprintCoverageSummary =
  components['schemas']['FingerprintCoverageSummary']
export type FingerprintJobSnapshot =
  components['schemas']['FingerprintJobSnapshot']
export type DuplicateMatchKind = components['schemas']['DuplicateMatchKind']
export type DuplicateTrackItem = components['schemas']['DuplicateTrackItem']
export type DuplicateGroup = components['schemas']['DuplicateGroup']
export type DuplicatesReport = components['schemas']['DuplicatesReport']

/** 默认声学指纹查重相似度阈值（百分比；90% 可显著减少不同歌手翻唱/同伴奏误报）。 */
export const DEFAULT_DUPLICATE_SIMILARITY_PCT = 90

/**
 * 格式化音频文件体积为可读字符串（B / KB / MB / GB）。
 *
 * # 参数
 * - `bytes`：文件字节数
 *
 * # 返回值
 * - `string`：格式化后的体积文案
 */
export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let value = bytes
  let idx = 0
  while (value >= 1024 && idx < units.length - 1) {
    value /= 1024
    idx += 1
  }
  return idx === 0
    ? `${Math.round(value)} B`
    : `${value.toFixed(1)} ${units[idx]}`
}

/**
 * 计算声学指纹覆盖率百分比（`0..=100` 整数）。
 *
 * # 参数
 * - `coverage`：后端返回的声学指纹覆盖率摘要
 *
 * # 返回值
 * - `number`：覆盖率百分比（0~100）
 */
export function computeCoveragePercent(
  coverage?: Pick<
    FingerprintCoverageSummary,
    'total_songs' | 'fingerprinted_songs'
  > | null,
): number {
  if (!coverage || coverage.total_songs <= 0) return 0
  return Math.min(
    100,
    Math.round((coverage.fingerprinted_songs / coverage.total_songs) * 100),
  )
}

/**
 * 组合单首曲目的技术音质规格摘要（格式、码率、采样率、位深、文件大小）。
 *
 * # 参数
 * - `track`：重复分组中的曲目对象
 *
 * # 返回值
 * - `string`：音质规格标签文本
 */
export function formatAudioSpecBadge(
  track: Pick<
    DuplicateTrackItem,
    'format' | 'bitrate' | 'sample_rate' | 'bit_depth' | 'file_size'
  >,
): string {
  const parts: string[] = []
  if (track.format) {
    parts.push(track.format.toUpperCase())
  }
  if (track.bitrate && track.bitrate > 0) {
    parts.push(`${track.bitrate} kbps`)
  }
  if (track.sample_rate && track.sample_rate > 0) {
    const khz = (track.sample_rate / 1000).toFixed(
      track.sample_rate % 1000 === 0 ? 0 : 1,
    )
    parts.push(
      track.bit_depth && track.bit_depth > 0
        ? `${khz}kHz/${track.bit_depth}bit`
        : `${khz}kHz`,
    )
  }
  if (track.file_size > 0) {
    parts.push(formatFileSize(track.file_size))
  }
  return parts.join(' · ') || '未知规格'
}

export interface DuplicateMatchBadgeMeta {
  label: string
  tone: 'exact' | 'acoustid' | 'acoustic'
}

/**
 * 根据命中来源类型与相似度生成查重分组的徽章标签与色调标识。
 *
 * # 参数
 * - `matchKind`：重复命中来源
 * - `similarity`：相似度（`0.0..=1.0`）
 *
 * # 返回值
 * - `DuplicateMatchBadgeMeta`：展示标签与色调标识
 */
export function getDuplicateMatchMeta(
  matchKind: DuplicateMatchKind,
  similarity: number,
): DuplicateMatchBadgeMeta {
  if (matchKind === 'exact_hash') {
    return { label: '完全一致', tone: 'exact' }
  }
  if (matchKind === 'acoustid') {
    return { label: '同 AcoustID', tone: 'acoustid' }
  }
  const pct = Math.round(Math.min(1, Math.max(0, similarity)) * 100)
  return { label: `跨格式同曲 · ${pct}%`, tone: 'acoustic' }
}

function escapeCsvCell(
  value: string | number | boolean | null | undefined,
): string {
  const raw = value == null ? '' : String(value)
  if (raw.includes(',') || raw.includes('"') || raw.includes('\n')) {
    return `"${raw.replace(/"/g, '""')}"`
  }
  return raw
}

/**
 * 将跨格式查重报告序列化为带 UTF-8 BOM 的 CSV 文本（兼容 Excel 与常见表格工具）。
 *
 * # 参数
 * - `report`：后端返回的重复曲目报告
 *
 * # 返回值
 * - `string`：可直接下载保存的 CSV 内容
 */
export function buildDuplicatesCsv(report: DuplicatesReport): string {
  const headers = [
    'group_id',
    'match_kind',
    'similarity_percent',
    'dismissed',
    'song_id',
    'recommended_keep',
    'title',
    'artist',
    'album',
    'format',
    'bitrate_kbps',
    'sample_rate_hz',
    'bit_depth',
    'file_size_bytes',
    'read_only',
    'keep_reason',
    'path',
  ]
  const lines = [headers.join(',')]
  for (const group of report.groups) {
    const simPct = Math.round(group.similarity * 100)
    for (const track of group.tracks) {
      lines.push(
        [
          group.group_id,
          group.match_kind,
          simPct,
          group.dismissed,
          track.song_id,
          track.recommended_keep,
          track.title,
          track.artist ?? '',
          track.album ?? '',
          track.format ?? '',
          track.bitrate ?? '',
          track.sample_rate ?? '',
          track.bit_depth ?? '',
          track.file_size,
          track.read_only,
          track.keep_reason,
          track.path,
        ]
          .map(escapeCsvCell)
          .join(','),
      )
    }
  }
  return `\uFEFF${lines.join('\n')}`
}

/**
 * 将跨格式查重报告格式化为可读 JSON 字符串。
 *
 * # 参数
 * - `report`：后端返回的重复曲目报告
 *
 * # 返回值
 * - `string`：格式化 JSON 文本
 */
export function buildDuplicatesJson(report: DuplicatesReport): string {
  return JSON.stringify(report, null, 2)
}

export interface DuplicateGroupContext {
  /** 组内存在 2 张以上不同专辑名（如原专辑与精选集合辑共存）。 */
  isCrossAlbum: boolean
  /** 组内存在 2 位以上不同艺人名（可能是翻唱、同伴奏或合唱不同版）。 */
  isDifferentArtist: boolean
  /** 组内去重后的非空专辑名列表。 */
  distinctAlbums: string[]
  /** 组内去重后的非空艺人名列表。 */
  distinctArtists: string[]
}

/**
 * 分析单个重复曲目分组的元信息语境，识别「跨专辑同曲」与「不同艺人」特征。
 *
 * # 参数
 * - `group`：重复曲目分组
 *
 * # 返回值
 * - `DuplicateGroupContext`：语境特征与去重专辑/艺人名清单
 */
export function analyzeDuplicateGroupContext(
  group: DuplicateGroup,
): DuplicateGroupContext {
  const albumMap = new Map<string, string>()
  const artistMap = new Map<string, string>()

  for (const track of group.tracks) {
    const album = track.album?.trim()
    if (album) {
      const key = album.toLowerCase()
      if (!albumMap.has(key)) albumMap.set(key, album)
    }
    const artist = track.artist?.trim()
    if (artist) {
      const key = artist.toLowerCase()
      if (!artistMap.has(key)) artistMap.set(key, artist)
    }
  }

  const distinctAlbums = [...albumMap.values()]
  const distinctArtists = [...artistMap.values()]
  return {
    isCrossAlbum: distinctAlbums.length >= 2,
    isDifferentArtist: distinctArtists.length >= 2,
    distinctAlbums,
    distinctArtists,
  }
}

export interface DuplicateGroupFilterOptions {
  /** 按命中来源过滤（`'all'` 为不限）。 */
  matchKind?: 'all' | DuplicateMatchKind
  /** 隐藏「跨专辑同曲」分组。 */
  hideCrossAlbum?: boolean
  /** 隐藏「不同艺人」分组。 */
  hideDifferentArtist?: boolean
}

/**
 * 按关键词、命中来源及「跨专辑 / 不同艺人」开关本地即时过滤重复曲目分组。
 *
 * # 参数
 * - `groups`：后端返回的重复曲目分组列表
 * - `keyword`：用户输入的搜索关键词
 * - `options`：可选的命中类型与语境过滤开关
 *
 * # 返回值
 * - `DuplicateGroup[]`：满足所有条件的分组子集
 */
export function filterDuplicateGroups(
  groups: DuplicateGroup[],
  keyword: string,
  options?: DuplicateGroupFilterOptions,
): DuplicateGroup[] {
  const clean = keyword.trim().toLowerCase()
  const matchKind = options?.matchKind ?? 'all'
  const hideCrossAlbum = Boolean(options?.hideCrossAlbum)
  const hideDifferentArtist = Boolean(options?.hideDifferentArtist)

  return groups.filter((group) => {
    if (matchKind !== 'all' && group.match_kind !== matchKind) {
      return false
    }
    if (hideCrossAlbum || hideDifferentArtist) {
      const ctx = analyzeDuplicateGroupContext(group)
      if (hideCrossAlbum && ctx.isCrossAlbum) return false
      if (hideDifferentArtist && ctx.isDifferentArtist) return false
    }
    if (!clean) return true
    return group.tracks.some((track) => {
      const hay = [
        track.title,
        track.artist ?? '',
        track.album ?? '',
        track.relative_path ?? '',
        track.path,
      ]
        .join('\n')
        .toLowerCase()
      return hay.includes(clean)
    })
  })
}

/**
 * 在浏览器中触发纯文本文件的本地下载（用于导出查重 CSV/JSON 清单）。
 *
 * # 参数
 * - `fileName`：下载文件名
 * - `content`：文本内容
 * - `mimeType`：MIME 类型
 *
 * # 返回值
 * - 无
 */
export function downloadTextFile(
  fileName: string,
  content: string,
  mimeType: string,
) {
  const blob = new Blob([content], { type: mimeType })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = fileName
  document.body.appendChild(link)
  link.click()
  document.body.removeChild(link)
  URL.revokeObjectURL(url)
}
