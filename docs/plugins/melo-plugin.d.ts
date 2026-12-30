/**
 * Melo v2 rquickjs 沙盒插件契约定义（TypeScript `.d.ts`）
 *
 * 插件包单目录结构（亦支持 `.zip` 打包上传安装）：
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
  'source' | 'lyrics' | 'metadata' | 'scrobbler' | 'playlist_import'

export type PluginConfigFieldType = 'text' | 'secret' | 'select' | 'boolean'

export interface PluginConfigSelectOption {
  value: string
  label: string
}

export interface PluginConfigField {
  /** 配置键名（匹配 `[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}`） */
  key: string
  /** 面向用户的表单字段标签 */
  label: string
  /** 字段类型（`secret` 类型在 API 脱敏、日志自动打码） */
  type: PluginConfigFieldType
  /** 是否必填 */
  required?: boolean
  /** 表单辅助说明 */
  description?: string
  /** 可选默认值 */
  default?: string | boolean
  /** 当 `type === 'select'` 时的候选项列表 */
  options?: PluginConfigSelectOption[]
}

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
  /** 可选主页 URL */
  homepage?: string
  /** 可选源码仓库 URL */
  repository?: string
  /** 可选声明要求的最低 Melo 宿主版本 */
  min_melo_version?: string
  /** 相对插件目录的入口 JS 文件名，默认 `"index.js"`（禁止路径穿越） */
  entry?: string
  /** 声明提供的扩展点能力列表 */
  capabilities: PluginCapability[]
  /** 权限声明 */
  permissions?: {
    /** 显式域名白名单（支持精确域名与 `*.example.com`，禁止 `*`） */
    domains: string[]
  }
  /** 声明式用户配置表单（宿主自动渲染并在本机 SQLite 中管理） */
  config_schema?: PluginConfigField[]
}

export type BinaryEncoding = 'utf8' | 'hex' | 'base64'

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
  /** 响应头（键统一小写） */
  headers: Record<string, string>
  /** 保留全部多条 `Set-Cookie` 原值，避免同名响应头覆盖丢失 */
  set_cookies: string[]
  body: string
  body_base64?: string
}

export interface AesCryptoOptions {
  mode: 'ecb' | 'cbc'
  data: string
  key: string
  iv?: string
  padding?: 'pkcs7' | 'none'
  dataEncoding?: BinaryEncoding
  keyEncoding?: BinaryEncoding
  ivEncoding?: BinaryEncoding
  outputEncoding?: BinaryEncoding
}

export interface Des3DecryptOptions {
  data: string
  key: string
  iv?: string
  mode?: 'ecb' | 'cbc'
  /** 默认 `'standard'`；`'qq_qrc'` 兼容历史 LE32 3DES 变体 */
  variant?: 'standard' | 'qq_qrc'
  padding?: 'pkcs7' | 'none'
  dataEncoding?: 'hex' | 'base64'
  keyEncoding?: BinaryEncoding
  ivEncoding?: BinaryEncoding
  outputEncoding?: BinaryEncoding
}

export interface MeloHostApi {
  http: {
    /** 受控 HTTP 桥接：强制校验 `permissions.domains` 白名单、禁重定向绕过、防 SSRF 与速率限制 */
    fetch(
      input: string | BridgeHttpRequest,
      init?: Omit<BridgeHttpRequest, 'url'>,
    ): Promise<BridgeHttpResponse>
  }
  /** 只读插件配置快照（来源于 `manifest.json#config_schema` 与用户在宿主的表单输入） */
  config: {
    get(key: string): string | boolean | null
    all(): Record<string, string | boolean>
  }
  /** 按插件隔离的 SQLite 持久化 KV 缓存（单值上限 64 KiB，单插件最多 256 键） */
  cache: {
    get(key: string): Promise<string | null>
    set(key: string, value: string, ttlSeconds?: number): Promise<void>
    delete(key: string): Promise<void>
  }
  /** 纯 Rust 宿主机密码学原语 */
  crypto: {
    md5(input: string, inputEncoding?: BinaryEncoding): string
    sha1(input: string, inputEncoding?: BinaryEncoding): string
    sha256(input: string, inputEncoding?: BinaryEncoding): string
    hmacSha256(
      key: string,
      data: string,
      opts?: {
        keyEncoding?: BinaryEncoding
        dataEncoding?: BinaryEncoding
        outputEncoding?: 'hex' | 'base64'
      },
    ): string
    aesEncrypt(opts: AesCryptoOptions): string
    aesDecrypt(opts: AesCryptoOptions): string
    des3Decrypt(opts: Des3DecryptOptions): string
    randomHex(bytes: number): string
    uuid(): string
  }
  /** 纯 Rust 编解码与解压（强制 8 MiB 输出上限防压缩炸弹） */
  codec: {
    base64Encode(input: string, inputEncoding?: 'utf8' | 'hex'): string
    base64Decode(base64: string, outputEncoding?: 'utf8' | 'hex'): string
    zlibInflate(
      input: string,
      opts?: {
        inputEncoding?: 'base64' | 'hex'
        outputEncoding?: BinaryEncoding
        rawDeflate?: boolean
      },
    ): string
    gzipDecompress(
      input: string,
      opts?: {
        inputEncoding?: 'base64' | 'hex'
        outputEncoding?: BinaryEncoding
      },
    ): string
  }
  /** 宿主机结构化日志（自动将 `secret` 配置值打码为 `[REDACTED]`） */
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
  /** 两阶段精准刮削时由宿主机回传的平台曲目 ID */
  external_id?: string
  /** 是否优先返回逐字歌词（YRC / QRC / KRC） */
  prefer_verbatim?: boolean
}

export interface PluginLyricsCandidate {
  id?: string
  title?: string
  artist?: string
  /** 歌词格式标识（`lrc` / `yrc` / `qrc` / `krc` / `plain`） */
  format?: 'lrc' | 'yrc' | 'qrc' | 'krc' | 'plain' | string
  /** 逐字歌词原文（YRC / QRC / KRC，由 Melo 前端原生 60fps 逐字渲染） */
  verbatim_lyrics?: string
  /** 带 `[mm:ss.xx]` 时间轴的 LRC 歌词（一键入库时优先内嵌） */
  synced_lyrics?: string
  /** 纯文本歌词 */
  plain_lyrics?: string
  /** 译文 LRC */
  translated_lyrics?: string
  /** 罗马音/音译 LRC */
  romanized_lyrics?: string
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
  /** 平台曲目唯一 ID（供两阶段精准查词与去重） */
  external_id?: string
  title?: string
  artist?: string
  album?: string
  album_artist?: string
  year?: number
  release_date?: string
  genre?: string
  track_number?: number
  disc_number?: number
  duration_seconds?: number
  composer?: string
  lyricist?: string
  arranger?: string
  language?: string
  grouping?: string
  bpm?: number
  comment?: string
  cover_url?: string
  cover_width?: number
  cover_height?: number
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
