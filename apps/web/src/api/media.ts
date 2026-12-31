import {
  createApiClient,
  ensureMediaTicket,
  getApiBaseUrl,
  getApiToken,
  getCurrentMediaTicket,
  unwrapApiData,
} from './core'
import type {
  ResolvedStreamQualityLabel,
  SongStreamSignalProbe,
  SongStreamUrlOptions,
  StreamFormat,
  StreamQuality,
  StreamQualityOption,
  SystemStreamCapabilities,
} from './types'

/**
 * 按当前浏览器实际协商的流式编码格式（Opus 或 MP3）格式化各档位的精确码率文案。
 *
 * # 参数
 * - `quality`：音质档位
 * - `format`：可选显式流式编码（缺省自动探测当前浏览器偏好）
 *
 * # 返回值
 * - `ResolvedStreamQualityLabel`：短名、编码码率与组合标签
 */
export function formatStreamQualityLabel(
  quality: StreamQuality,
  format?: StreamFormat,
): ResolvedStreamQualityLabel {
  if (quality === 'original') {
    return {
      short: '原音质',
      codecBitrate: '无损直出',
      compact: '原音质 · 无损直出',
    }
  }
  const activeFormat = format ?? detectPreferredStreamFormat()
  const codecName =
    activeFormat === 'opus' ? 'Opus' : activeFormat === 'mp3' ? 'MP3' : 'AAC'
  const kbpsMap: Record<
    Exclude<StreamQuality, 'original'>,
    { short: string; opus: number; legacy: number }
  > = {
    saver: { short: '省流', opus: 96, legacy: 128 },
    balanced: { short: '均衡', opus: 160, legacy: 192 },
    high: { short: '高音质', opus: 256, legacy: 320 },
  }
  const entry = kbpsMap[quality]
  const kbps = activeFormat === 'opus' ? entry.opus : entry.legacy
  const codecBitrate = `${codecName} ${kbps}k`
  return {
    short: entry.short,
    codecBitrate,
    compact: `${entry.short} · ${codecBitrate}`,
  }
}

/** 四档音质配置元数据（底栏快捷切换器与设置页共用）。 */
export const STREAM_QUALITY_OPTIONS: StreamQualityOption[] = [
  {
    value: 'saver',
    label: '省流模式',
    shortLabel: '省流',
    bitrate: 'Opus 96k / MP3 128k',
    description: '约 2.9 MB/首，弱网移动流量极限省流秒开',
  },
  {
    value: 'balanced',
    label: '均衡模式（Web 默认）',
    shortLabel: '均衡',
    bitrate: 'Opus 160k / MP3 192k',
    description: '约 4.8 MB/首，流式秒开与盲听透明音质兼顾',
  },
  {
    value: 'high',
    label: '高音质模式',
    shortLabel: '高音质',
    bitrate: 'Opus 256k / MP3 320k',
    description: '约 7.6 MB/首，高码率有损流式播放',
  },
  {
    value: 'original',
    label: '原音质直出（桌面默认）',
    shortLabel: '原音质',
    bitrate: '无损原文件',
    description: '零转码直出原始 FLAC / WAV 等母带文件',
  },
]

/**
 * 轻量探测指定歌曲在当前音质/编码下的真实服务端交付方式（仅发 `HEAD`，不触发转码）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `quality`：目标音质档位
 * - `format`：偏好流式格式
 *
 * # 返回值
 * - `Promise<SongStreamSignalProbe | null>`：真实交付模式与编码摘要
 */
export async function probeSongStreamSignal(
  songId: number,
  quality: StreamQuality,
  format?: StreamFormat,
): Promise<SongStreamSignalProbe | null> {
  const token = getApiToken()
  if (token) await ensureMediaTicket()
  const url = buildSongStreamUrl(songId, quality, {
    format: quality !== 'original' ? format : undefined,
  })
  const resp = await fetch(url, {
    method: 'HEAD',
    cache: 'no-store',
    credentials: token ? 'omit' : 'include',
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) return null
  return {
    mode: resp.headers.get('x-melo-stream-mode'),
    format: resp.headers.get('x-melo-stream-format'),
    quality: resp.headers.get('x-melo-stream-quality'),
    contentType: resp.headers.get('content-type'),
  }
}

let cachedPreferredFormat: StreamFormat | null = null

/**
 * 探测当前浏览器最适合的低延迟流式音频格式：
 * 现代浏览器优先 `Ogg/Opus`（编码快 2–3 倍、体积更小、同码率音质更佳），不支持时自动回退 `MP3`。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `StreamFormat`：`'opus'` 或 `'mp3'`
 */
export function detectPreferredStreamFormat(): StreamFormat {
  if (cachedPreferredFormat) return cachedPreferredFormat
  if (typeof document === 'undefined') return 'opus'
  try {
    const audio = document.createElement('audio')
    if (
      typeof audio.canPlayType === 'function' &&
      audio.canPlayType('audio/ogg; codecs="opus"') !== ''
    ) {
      cachedPreferredFormat = 'opus'
      return cachedPreferredFormat
    }
  } catch {
    // 极端受限环境下退回全平台兼容的 MP3 流
  }
  cachedPreferredFormat = 'mp3'
  return cachedPreferredFormat
}

/** 仅用于单测重置格式探测缓存。 */
export function resetPreferredStreamFormatCache(): void {
  cachedPreferredFormat = null
}

/**
 * 读取服务端 `/api/system/config` 中的流媒体转码能力（是否检测到 ffmpeg、版本与缓存上限）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<SystemStreamCapabilities | null>`：解析后的流能力摘要；旧版服务端无该字段时返回 `null`
 */
export async function fetchSystemStreamCapabilities(): Promise<SystemStreamCapabilities | null> {
  const api = createApiClient()
  const resp = await api.GET('/api/system/config')
  const raw = unwrapApiData(resp) as {
    stream?: Partial<SystemStreamCapabilities>
  } | null
  const stream = raw?.stream
  if (!stream || typeof stream.transcode_available !== 'boolean') {
    return null
  }
  return {
    transcode_enabled: Boolean(stream.transcode_enabled),
    transcode_available: stream.transcode_available,
    ffmpeg_version:
      typeof stream.ffmpeg_version === 'string' ? stream.ffmpeg_version : null,
    transcode_cache_max_bytes: Number(stream.transcode_cache_max_bytes ?? 0),
    transcode_max_concurrency: Number(stream.transcode_max_concurrency ?? 2),
    supported_qualities: Array.isArray(stream.supported_qualities)
      ? (stream.supported_qualities as StreamQuality[])
      : ['original', 'high', 'balanced', 'saver'],
    supported_formats: Array.isArray(stream.supported_formats)
      ? (stream.supported_formats as StreamFormat[])
      : [],
    default_format:
      stream.default_format === 'opus' ||
      stream.default_format === 'mp3' ||
      stream.default_format === 'm4a'
        ? stream.default_format
        : null,
  }
}

/**
 * 构造音频流 URL（供浏览器原生 `<audio>` 拉流播放，支持按需流式转码、编码协商、实时 Seek 偏移、版本指纹与可选短期票据）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `quality`：可选音质档位（`saver` / `balanced` / `high` / `original`）
 * - `options`：可选格式、起播偏移与版本指纹参数
 *
 * # 返回值
 * - `string`：可直接赋值给 `audio.src` 的完整流地址
 */
export function buildSongStreamUrl(
  songId: number,
  quality?: StreamQuality,
  options?: SongStreamUrlOptions,
): string {
  const base = getApiBaseUrl()
  const token = getCurrentMediaTicket()
  const params = new URLSearchParams()
  if (quality) {
    params.set('quality', quality)
  }
  if (options?.format && quality && quality !== 'original') {
    params.set('format', options.format)
  }
  if (
    options?.offsetSeconds != null &&
    Number.isFinite(options.offsetSeconds) &&
    options.offsetSeconds > 0
  ) {
    params.set('offset', options.offsetSeconds.toFixed(2))
  }
  const rawVersion = options?.version
  if (typeof rawVersion === 'number') {
    if (Number.isFinite(rawVersion) && rawVersion > 0) {
      params.set('v', String(Math.trunc(rawVersion)))
    }
  } else if (typeof rawVersion === 'string') {
    const trimmed = rawVersion.trim()
    if (trimmed) {
      params.set('v', trimmed)
    }
  }
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/library/songs/${songId}/stream${qs ? `?${qs}` : ''}`
}

/**
 * 构造歌单自定义封面图片 URL（附带内容 SHA-256 版本参数以自动穿透缓存，并兼容媒体票据鉴权）。
 *
 * # 参数
 * - `playlistName`：歌单名称
 * - `sha256`：封面 Blob SHA-256（可选，用于缓存版本戳）
 *
 * # 返回值
 * - `string`：可直接用于 `<img src>` 的完整地址
 */
export function buildPlaylistCoverUrl(
  playlistName: string,
  sha256?: string | null,
): string {
  const base = getApiBaseUrl()
  const token = getCurrentMediaTicket()
  const params = new URLSearchParams()
  if (sha256) {
    params.set('v', sha256.slice(0, 12))
  }
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/playlists/${encodeURIComponent(playlistName)}/cover${qs ? `?${qs}` : ''}`
}

/**
 * 构造受插件域名白名单保护的封面图片代理 URL（规避外链防盗链与 CORS，兼容 Cookie 与短期媒体票据）。
 *
 * # 参数
 * - `pluginId`：来源插件 ID
 * - `rawUrl`：插件返回的原始封面 URL
 *
 * # 返回值
 * - `string | null`：可赋值给 `<img src>` 的代理地址；`rawUrl` 为空时返回 `null`
 */
export function buildPluginImageUrl(
  pluginId: string,
  rawUrl?: string | null,
): string | null {
  const cleaned = rawUrl?.trim()
  if (!cleaned) return null
  const base = getApiBaseUrl()
  const token = getCurrentMediaTicket()
  const params = new URLSearchParams()
  params.set('url', cleaned)
  if (token) {
    params.set('token', token)
  }
  return `${base}/api/plugins/${encodeURIComponent(pluginId)}/image?${params.toString()}`
}

/**
 * 构造曲目伴随 MV 视频流 URL（支持 HTTP Range 拖拽与媒体票据鉴权）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 *
 * # 返回值
 * - `string`：可直接赋值给 `<video src>` 的地址
 */
export function buildSongMvUrl(songId: number): string {
  const base = getApiBaseUrl()
  const token = getCurrentMediaTicket()
  const params = new URLSearchParams()
  if (token) {
    params.set('token', token)
  }
  const qs = params.toString()
  return `${base}/api/library/songs/${songId}/mv${qs ? `?${qs}` : ''}`
}

/**
 * 静默触发服务端低优先级后台预热指定曲目的转码缓存（切下一首时直接命中缓存毫秒起播）。
 *
 * # 参数
 * - `songId`：下一首歌曲 ID
 * - `quality`：目标音质档位
 * - `format`：偏好流式格式
 *
 * # 返回值
 * - `Promise<void>`：完成或温和忽略
 */
export async function prewarmSongStream(
  songId: number,
  quality: StreamQuality,
  format?: StreamFormat,
): Promise<void> {
  if (quality === 'original') return
  const api = createApiClient()
  await api.POST('/api/library/songs/{id}/stream/prewarm', {
    params: {
      path: { id: songId },
      query: {
        quality,
        format,
      },
    },
  })
}

const ARTWORK_REV_STORAGE_KEY = 'melo.v2.artworkRevisions'
const MAX_STORED_ARTWORK_REVISIONS = 64

let artworkRevisionsLoaded = false
let globalArtworkRevision = 0
let latestArtworkRevision = 0
const songArtworkRevisions = new Map<number, number>()

function ensureArtworkRevisionsLoaded(): void {
  if (artworkRevisionsLoaded) return
  artworkRevisionsLoaded = true
  if (typeof window === 'undefined') return
  try {
    const raw = window.sessionStorage.getItem(ARTWORK_REV_STORAGE_KEY)
    if (!raw) return
    const parsed = JSON.parse(raw) as {
      global?: unknown
      songs?: Record<string, unknown>
    }
    if (typeof parsed.global === 'number' && Number.isFinite(parsed.global)) {
      globalArtworkRevision = Math.max(0, Math.trunc(parsed.global))
      latestArtworkRevision = Math.max(
        latestArtworkRevision,
        globalArtworkRevision,
      )
    }
    if (parsed.songs && typeof parsed.songs === 'object') {
      for (const [k, v] of Object.entries(parsed.songs)) {
        const id = Number(k)
        if (
          Number.isInteger(id) &&
          id > 0 &&
          typeof v === 'number' &&
          Number.isFinite(v) &&
          v > 0
        ) {
          const rev = Math.trunc(v)
          songArtworkRevisions.set(id, rev)
          latestArtworkRevision = Math.max(latestArtworkRevision, rev)
        }
      }
    }
  } catch {
    // 忽略 sessionStorage 不可用或损坏数据
  }
}

function persistArtworkRevisions(): void {
  if (typeof window === 'undefined') return
  try {
    const entries = Array.from(songArtworkRevisions.entries()).slice(
      -MAX_STORED_ARTWORK_REVISIONS,
    )
    const songs: Record<string, number> = {}
    for (const [id, rev] of entries) {
      songs[String(id)] = rev
    }
    window.sessionStorage.setItem(
      ARTWORK_REV_STORAGE_KEY,
      JSON.stringify({ global: globalArtworkRevision, songs }),
    )
  } catch {
    // 忽略隐私模式或配额限制
  }
}

const artworkRevisionListeners = new Set<() => void>()

function notifyArtworkRevisionListeners(): void {
  for (const listener of artworkRevisionListeners) {
    listener()
  }
}

/**
 * 读取指定歌曲当前的封面缓存版本号（与 `buildSongArtworkUrl` 一致，供 React 组件订阅封面即时刷新）。
 *
 * # 参数
 * - `songId`：目标歌曲 ID（空值返回全局版本号）
 *
 * # 返回值
 * - `number`：当前生效版本号
 */
export function getSongArtworkRevision(songId?: number | null): number {
  ensureArtworkRevisionsLoaded()
  if (songId == null || !Number.isInteger(songId) || songId <= 0) {
    return globalArtworkRevision
  }
  return Math.max(globalArtworkRevision, songArtworkRevisions.get(songId) ?? 0)
}

/**
 * 订阅歌曲封面版本号变更事件（供 `useSyncExternalStore` 消费，刮削或更换封面后无需切歌即刷新 `<img>` 与动态配色）。
 *
 * # 参数
 * - `listener`：版本号更新时触发的回调
 *
 * # 返回值
 * - `() => void`：取消订阅函数
 */
export function subscribeSongArtworkRevision(listener: () => void): () => void {
  artworkRevisionListeners.add(listener)
  return () => {
    artworkRevisionListeners.delete(listener)
  }
}

/**
 * 递增歌曲封面缓存版本戳，在更换封面或批量回写后立即穿透浏览器 24h 磁盘缓存。
 *
 * # 参数
 * - `songId`：可选歌曲 ID；缺省表示全局刷新（适用于目录级 `cover.jpg` 更新或批量回写）
 *
 * # 返回值
 * - `number`：递增后的最新版本号
 */
export function bumpSongArtworkRevision(songId?: number | null): number {
  ensureArtworkRevisionsLoaded()
  const next = Math.max(latestArtworkRevision + 1, Date.now())
  latestArtworkRevision = next
  if (songId == null || !Number.isInteger(songId) || songId <= 0) {
    globalArtworkRevision = next
    persistArtworkRevisions()
    notifyArtworkRevisionListeners()
    return globalArtworkRevision
  }
  songArtworkRevisions.delete(songId)
  songArtworkRevisions.set(songId, next)
  if (songArtworkRevisions.size > MAX_STORED_ARTWORK_REVISIONS) {
    const oldestKey = songArtworkRevisions.keys().next().value
    if (oldestKey !== undefined) {
      songArtworkRevisions.delete(oldestKey)
    }
  }
  persistArtworkRevisions()
  notifyArtworkRevisionListeners()
  return next
}

/** 仅用于单测重置封面版本戳状态。 */
export function resetSongArtworkRevisions(): void {
  artworkRevisionListeners.clear()
  artworkRevisionsLoaded = true
  globalArtworkRevision = 0
  latestArtworkRevision = 0
  songArtworkRevisions.clear()
  if (typeof window !== 'undefined') {
    try {
      window.sessionStorage.removeItem(ARTWORK_REV_STORAGE_KEY)
    } catch {
      // ignore
    }
  }
}

/**
 * 构造歌曲封面图片 URL（未换图时保持稳定 URL 命中 24h 浏览器缓存；换图后自动附带 `&v=` 穿透旧缓存）。
 *
 * # 参数
 * - `songId`：歌曲 ID
 * - `size`：`thumb`（列表缩略图）或 `full`（沉浸大图）
 *
 * # 返回值
 * - `string`：封面图片地址
 */
export function buildSongArtworkUrl(
  songId: number,
  size: 'thumb' | 'full' = 'thumb',
): string {
  ensureArtworkRevisionsLoaded()
  const base = getApiBaseUrl()
  const token = getCurrentMediaTicket()
  const params = new URLSearchParams({ size })
  const rev = Math.max(
    globalArtworkRevision,
    songArtworkRevisions.get(songId) ?? 0,
  )
  if (rev > 0) {
    params.set('v', String(rev))
  }
  if (token) {
    params.set('token', token)
  }
  return `${base}/api/library/songs/${songId}/artwork?${params.toString()}`
}
