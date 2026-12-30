import { triggerBlobDownload } from '../lib/format'
import {
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  unwrapApiData,
} from './core'
import type {
  CustomFontListResponse,
  CustomFontRecord,
  ExportPathMode,
  PlaylistFileFormat,
  PluginSummary,
  RecognizeAudioResponse,
} from './types'

/** 支持导出/导入的 5 种歌单格式元数据。 */
export const PLAYLIST_EXPORT_FORMATS: {
  format: PlaylistFileFormat
  label: string
  description: string
  supportsPathMode: boolean
}[] = [
  {
    format: 'm3u8',
    label: 'M3U8 通用歌单',
    description: 'UTF-8 编码，跨播放器最通用',
    supportsPathMode: true,
  },
  {
    format: 'json',
    label: 'Melo JSON 无损备份',
    description: '含音频指纹与完整元数据，换机 100% 恢复',
    supportsPathMode: false,
  },
  {
    format: 'pls',
    label: 'PLS 歌单',
    description: '兼容 Winamp / MPD / 电台工具',
    supportsPathMode: true,
  },
  {
    format: 'xspf',
    label: 'XSPF (XML)',
    description: '兼容 VLC / Strawberry / Clementine',
    supportsPathMode: true,
  },
  {
    format: 'csv',
    label: 'CSV 表格',
    description: '兼容 Excel / Exportify / 第三方平台迁移',
    supportsPathMode: false,
  },
]

/**
 * 从响应头 `Content-Disposition` 解析 RFC 5987 UTF-8 文件名，失败时回退默认文件名。
 *
 * # 参数
 * - `headerValue`：`Content-Disposition` 响应头文本
 * - `fallback`：回退文件名
 *
 * # 返回值
 * - `string`：可直接用于下载保存的文件名
 */
export function parseDownloadFilename(
  headerValue: string | null,
  fallback: string,
): string {
  if (!headerValue) return fallback
  const starMatch = headerValue.match(/filename\*\s*=\s*UTF-8''([^;]+)/i)
  if (starMatch?.[1]) {
    try {
      return decodeURIComponent(starMatch[1].trim())
    } catch {
      // 忽略异常编码，退回普通 filename
    }
  }
  const plainMatch = headerValue.match(/filename\s*=\s*"([^"]+)"/i)
  if (plainMatch?.[1]) {
    return plainMatch[1].trim()
  }
  return fallback
}

/**
 * 通过带鉴权的 `fetch` 下载任意歌单为指定格式文件并触发浏览器保存。
 *
 * # 参数
 * - `playlistName`：歌单名
 * - `format`：目标格式（`m3u8` / `json` / `pls` / `xspf` / `csv`）
 * - `pathMode`：路径策略（`relative` 默认或 `absolute`）
 *
 * # 返回值
 * - `Promise<string>`：实际下载的文件名
 */
export async function downloadPlaylistExport(
  playlistName: string,
  format: PlaylistFileFormat,
  pathMode: ExportPathMode = 'relative',
): Promise<string> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams({ format, path_mode: pathMode })
  const url = `${base}/api/playlists/${encodeURIComponent(playlistName)}/export?${params.toString()}`
  const resp = await fetch(url, {
    method: 'GET',
    credentials: token ? 'omit' : 'include',
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) {
    throw new Error(`导出失败 (HTTP ${resp.status})`)
  }
  const blob = await resp.blob()
  const fallback = `${playlistName}.${format}`
  const fileName = parseDownloadFilename(
    resp.headers.get('content-disposition'),
    fallback,
  )
  triggerBlobDownload(blob, fileName)
  return fileName
}

/**
 * 上传原始音频片段二进制字节至 `/api/library/recognize/audio` 执行纯本地曲库离线识曲。
 *
 * # 参数
 * - `payload`：音频文件 `File`/`Blob` 或 WAV 字节数组
 * - `filename`：文件名（供后端推断音频容器格式）
 * - `topK`：最多返回候选曲目数（默认 5）
 *
 * # 返回值
 * - `Promise<RecognizeAudioResponse>`：识曲命中结果与时间偏移
 */
export async function uploadRecognizeAudio(
  payload: Blob | Uint8Array,
  filename: string,
  topK = 5,
): Promise<RecognizeAudioResponse> {
  const baseUrl = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams({
    filename,
    top_k: String(Math.max(1, Math.min(20, topK))),
  })
  const url = `${baseUrl}/api/library/recognize/audio?${params.toString()}`
  const body =
    payload instanceof Blob
      ? payload
      : new Blob([payload.slice().buffer], { type: 'application/octet-stream' })
  const resp = await fetch(url, {
    method: 'POST',
    credentials: token ? 'omit' : 'include',
    headers: {
      'Content-Type': 'application/octet-stream',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body,
  })
  const json = (await resp.json().catch(() => null)) as {
    code?: number
    msg?: string
    data?: RecognizeAudioResponse | null
  } | null
  if (!resp.ok || !json || json.code !== 0 || !json.data) {
    throw new Error(json?.msg || `识曲请求失败 (HTTP ${resp.status})`)
  }
  return json.data
}

/**
 * 查询已入库自定义字体列表与精选免费开源字体目录。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<CustomFontListResponse>`：自定义字体列表与目录
 */
export async function listCustomFonts(): Promise<CustomFontListResponse> {
  const api = createApiClient()
  const resp = await api.GET('/api/fonts')
  return unwrapApiData(resp)
}

/**
 * 上传个人歌词字体文件（`.woff2` / `.ttf` / `.otf`，最大 32 MiB，走原始二进制流避免 Base64 膨胀）。
 *
 * # 参数
 * - `file`：待上传字体文件
 * - `name`：可选展示名（默认从文件名推导）
 *
 * # 返回值
 * - `Promise<CustomFontRecord>`：已入库的自定义字体记录
 */
export async function uploadCustomFont(
  file: File,
  name?: string,
): Promise<CustomFontRecord> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const params = new URLSearchParams()
  if (name?.trim()) params.set('name', name.trim())
  if (file.name) params.set('filename', file.name)
  const qs = params.toString()
  const url = `${base}/api/fonts${qs ? `?${qs}` : ''}`
  const resp = await fetch(url, {
    method: 'POST',
    headers: {
      'Content-Type': 'application/octet-stream',
      ...(token ? { Authorization: `Bearer ${token}` } : {}),
    },
    body: file,
  })
  const parsed = (await resp.json().catch(() => null)) as {
    data?: CustomFontRecord
    error?: { message?: string }
  } | null
  if (!resp.ok || !parsed?.data) {
    throw new Error(
      parsed?.error?.message ?? `上传字体失败 (HTTP ${resp.status})`,
    )
  }
  return parsed.data
}

/**
 * 从后端拉取已入库自定义字体的原始字节（带 Bearer Token 鉴权，并享受后端不可变强缓存）。
 *
 * # 参数
 * - `fontId`：自定义字体 ID
 *
 * # 返回值
 * - `Promise<ArrayBuffer>`：字体文件原始二进制
 */
export async function fetchCustomFontBinary(
  fontId: number,
): Promise<ArrayBuffer> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const url = `${base}/api/fonts/${fontId}/file`
  const resp = await fetch(url, {
    headers: token ? { Authorization: `Bearer ${token}` } : undefined,
  })
  if (!resp.ok) {
    throw new Error(`加载自定义字体失败 (HTTP ${resp.status})`)
  }
  return await resp.arrayBuffer()
}

/**
 * 删除指定已入库自定义字体。
 *
 * # 参数
 * - `fontId`：自定义字体 ID
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function deleteCustomFont(fontId: number): Promise<void> {
  const api = createApiClient()
  const resp = await api.DELETE('/api/fonts/{id}', {
    params: { path: { id: fontId } },
  })
  unwrapApiData(resp)
}

/**
 * 触发服务端从内置白名单开源目录拉取精选字体并入库 `BlobStore`。
 *
 * # 参数
 * - `catalogKey`：目录键（如 `lxgw-wenkai` / `noto-serif-sc` / `smiley-sans`）
 *
 * # 返回值
 * - `Promise<CustomFontRecord>`：已入库字体记录
 */
export async function installCatalogFont(
  catalogKey: string,
): Promise<CustomFontRecord> {
  const api = createApiClient()
  const resp = await api.POST('/api/fonts/catalog/{key}/install', {
    params: { path: { key: catalogKey } },
  })
  return unwrapApiData(resp)
}

/**
 * 读取指定命名空间的跨端服务端偏好（未配置时返回 `null`）。
 *
 * # 参数
 * - `namespace`：偏好命名空间（如 `player_skin`）
 *
 * # 返回值
 * - `Promise<Record<string, unknown> | null>`：JSON 对象或 `null`
 */
export async function fetchUserPreference(
  namespace: string,
): Promise<Record<string, unknown> | null> {
  const api = createApiClient()
  const resp = await api.GET('/api/user/preferences/{namespace}', {
    params: { path: { namespace } },
  })
  const data = unwrapApiData(resp)
  if (
    !data.found ||
    !data.preference ||
    typeof data.preference.payload !== 'object' ||
    data.preference.payload === null ||
    Array.isArray(data.preference.payload)
  ) {
    return null
  }
  return data.preference.payload as Record<string, unknown>
}

/**
 * 保存指定命名空间的跨端服务端偏好 JSON。
 *
 * # 参数
 * - `namespace`：偏好命名空间（如 `player_skin`）
 * - `payload`：待持久化对象
 *
 * # 返回值
 * - `Promise<void>`
 */
export async function saveUserPreference(
  namespace: string,
  payload: object,
): Promise<void> {
  const api = createApiClient()
  const resp = await api.PUT('/api/user/preferences/{namespace}', {
    params: { path: { namespace } },
    body: { payload },
  })
  unwrapApiData(resp)
}

/**
 * 上传本地 `.zip` 插件压缩包至宿主机并触发预校验与热重载。
 *
 * # 参数
 * - `file`：浏览器选择的 `.zip` 文件对象
 *
 * # 返回值
 * - `Promise<PluginSummary>`：安装并重载成功后的插件摘要
 */
export async function installPluginZip(file: File): Promise<PluginSummary> {
  const base = getApiBaseUrl()
  const token = getApiToken()
  const bytes = await file.arrayBuffer()
  const headers: Record<string, string> = {
    'Content-Type': 'application/zip',
  }
  if (token) {
    headers.Authorization = `Bearer ${token}`
  }
  const resp = await fetch(`${base}/api/plugins/install`, {
    method: 'POST',
    credentials: token ? 'omit' : 'include',
    headers,
    body: bytes,
  })
  const payload = (await resp.json().catch(() => null)) as {
    code?: number
    msg?: string
    data?: PluginSummary
  } | null
  if (!resp.ok || !payload || payload.code !== 0 || !payload.data) {
    throw new Error(payload?.msg || `安装插件失败 (HTTP ${resp.status})`)
  }
  return payload.data
}
