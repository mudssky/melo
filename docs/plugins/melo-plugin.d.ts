/**
 * Melo v2 rquickjs 沙盒插件契约定义（TypeScript `.d.ts`）
 *
 * 插件包单目录结构：
 * ```text
 * plugins/<plugin-id>/
 * ├── manifest.json
 * └── index.js
 * ```
 *
 * `index.js` 可通过 `globalThis.meloPlugin = { ... }` 或 `module.exports = { ... }` 导出以下 5 类扩展点中的任意子集。
 * 所有网络访问必须经由宿主机受控桥接 `melo.http.fetch(...)`，仅允许访问 `manifest.json` 中 `permissions.domains` 显式声明的域名。
 */

export type PluginCapability =
  | 'source'
  | 'lyrics'
  | 'metadata'
  | 'scrobbler'
  | 'playlist_import'

export interface PluginManifest {
  /** 插件唯一 ID，匹配 `[a-z0-9][a-z0-9_-]{0,63}` */
  id: string
  /** 插件展示名称 */
  name: string
  /** 语义化版本号 */
  version?: string
  /** 功能简介 */
  description?: string
  /** 作者信息 */
  author?: string
  /** 相对插件目录的入口 JS 文件名，默认 `"index.js"`（禁止路径穿越） */
  entry?: string
  /** 声明提供的扩展点能力列表 */
  capabilities: PluginCapability[]
  /** 权限声明 */
  permissions?: {
    /** 显式域名白名单（支持精确域名与 `*.example.com`，禁止 `*`） */
    domains: string[]
  }
}

export interface BridgeHttpRequest {
  url: string
  method?: 'GET' | 'POST' | 'PUT' | 'DELETE' | 'HEAD' | 'PATCH'
  headers?: Record<string, string>
  body?: string
  timeout_ms?: number
  response_as_base64?: boolean
}

export interface BridgeHttpResponse {
  status: number
  ok: boolean
  headers: Record<string, string>
  body: string
  body_base64?: string
}

export interface MeloHostApi {
  http: {
    /** 受控 HTTP 桥接：强制校验 `permissions.domains` 白名单、禁重定向绕过、防 SSRF 与速率限制 */
    fetch(
      input: string | BridgeHttpRequest,
      init?: Omit<BridgeHttpRequest, 'url'>,
    ): Promise<BridgeHttpResponse>
  }
  /** 宿主机结构化日志 */
  log(level: 'debug' | 'info' | 'warn' | 'error', message: string): void
}

export interface PluginTrack {
  id: string
  title: string
  artist?: string
  album?: string
  duration_seconds?: number
  cover_url?: string
  track_number?: number
  year?: number
  genre?: string
  available_qualities?: string[]
  plugin_id?: string
}

export interface TrackSearchRequest {
  query: string
  artist?: string
  album?: string
  limit?: number
}

export interface TrackSearchResponse {
  tracks: PluginTrack[]
}

export interface StreamResolveRequest {
  track_id: string
  preferred_quality?: string
}

export interface StreamResolveResponse {
  url: string
  format?: string
  bitrate_kbps?: number
  sample_rate?: number
  quality?: string
  headers?: Record<string, string>
  expires_at?: number
}

export interface LyricsSearchRequest {
  title: string
  artist?: string
  album?: string
  duration_seconds?: number
}

export interface PluginLyricsCandidate {
  id?: string
  title?: string
  artist?: string
  /** 带 `[mm:ss.xx]` 时间轴的 LRC 歌词（一键入库时优先内嵌） */
  synced_lyrics?: string
  /** 纯文本歌词 */
  plain_lyrics?: string
  translated_lyrics?: string
  plugin_id?: string
}

export interface LyricsSearchResponse {
  candidates: PluginLyricsCandidate[]
}

export interface MetadataScrapeRequest {
  title: string
  artist?: string
  album?: string
  file_name_hint?: string
}

export interface PluginMetadataCandidate {
  title?: string
  artist?: string
  album?: string
  album_artist?: string
  year?: number
  genre?: string
  track_number?: number
  disc_number?: number
  cover_url?: string
  lyrics_lrc?: string
  confidence?: number
  plugin_id?: string
}

export interface MetadataScrapeResponse {
  candidates: PluginMetadataCandidate[]
}

export type ScrobbleEventKind = 'now_playing' | 'scrobble'

export interface ScrobbleRequest {
  event: ScrobbleEventKind
  title: string
  artist: string
  album?: string
  duration_seconds?: number
  played_at_unix: number
}

export interface ScrobbleResponse {
  accepted: boolean
  message?: string
  plugin_id?: string
}

export interface PlaylistImportRequest {
  url_or_id: string
}

export interface PlaylistImportResponse {
  name: string
  description?: string
  cover_url?: string
  tracks: PluginTrack[]
  plugin_id?: string
}

export interface MeloPlugin {
  /** 扩展点 1A：音源搜索 */
  searchTracks?(
    req: TrackSearchRequest,
  ): Promise<TrackSearchResponse> | TrackSearchResponse
  /** 扩展点 1B：音频流地址解析 */
  resolveStream?(
    req: StreamResolveRequest,
  ): Promise<StreamResolveResponse> | StreamResolveResponse
  /** 扩展点 2：歌词搜索 */
  searchLyrics?(
    req: LyricsSearchRequest,
  ): Promise<LyricsSearchResponse> | LyricsSearchResponse
  /** 扩展点 3：元数据与封面刮削 */
  scrapeMetadata?(
    req: MetadataScrapeRequest,
  ): Promise<MetadataScrapeResponse> | MetadataScrapeResponse
  /** 扩展点 4：播放记录上报 */
  scrobble?(req: ScrobbleRequest): Promise<ScrobbleResponse> | ScrobbleResponse
  /** 扩展点 5：外部歌单导入 */
  importPlaylist?(
    req: PlaylistImportRequest,
  ): Promise<PlaylistImportResponse> | PlaylistImportResponse
}

declare global {
  const melo: MeloHostApi
  var meloPlugin: MeloPlugin | undefined
}
