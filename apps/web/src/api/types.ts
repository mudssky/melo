import type { components } from './schema.d.ts'

export type SongSummary = components['schemas']['LibrarySongSummary']
export type SongDetail = components['schemas']['LibrarySongDetail']
export type LibraryStats = components['schemas']['LibraryStatsResponse']
export type AlbumItem = components['schemas']['LibraryAlbumItem']
export type PlaylistSummary = components['schemas']['PlaylistSummaryResponse']
export type PlaylistDetail = components['schemas']['PlaylistDetailResponse']
export type AudioEngineStatus = components['schemas']['AudioEngineStatus']
export type AudioOutputDeviceInfo =
  components['schemas']['AudioOutputDeviceInfo']
export type AudioLevelSnapshot = components['schemas']['AudioLevelSnapshot']
export type PluginCapability = components['schemas']['PluginCapability']
export type PluginConfigField = components['schemas']['PluginConfigField']
export type PluginSummary = components['schemas']['PluginSummary']
export type PluginTrack = components['schemas']['PluginTrack']
export type PluginLyricsCandidate =
  components['schemas']['PluginLyricsCandidate']
export type ScrapePluginError = components['schemas']['ScrapePluginError']
export type ScrapeMetadataItem = components['schemas']['ScrapeMetadataItem']
export type ScrapeSearchResponse = components['schemas']['ScrapeSearchResponse']
export type ScrapeResolveResponse =
  components['schemas']['ScrapeResolveResponse']
export type ScrapeApplyMode = components['schemas']['ScrapeApplyMode']
export type ScrapeApplyFields = components['schemas']['ScrapeApplyFields']
export type ScrapeApplyRequest = components['schemas']['ScrapeApplyRequest']
export type ScrapeApplyResponse = components['schemas']['ScrapeApplyResponse']
export type ScrapeBatchSongSummary =
  components['schemas']['ScrapeBatchSongSummary']
export type ScrapeBatchPreviewItem =
  components['schemas']['ScrapeBatchPreviewItem']
export type UpdateSongTagsRequest =
  components['schemas']['UpdateSongTagsRequest']
export type LyricsResponse = components['schemas']['LibraryLyricsResponse']
export type PlayerSnapshot = components['schemas']['PlayerSnapshot']
export type AuthStatus = components['schemas']['AuthStatusResponse']
export type LibraryRootRecord = components['schemas']['LibraryRootRecord']
export type ScanProgressSnapshot = components['schemas']['ScanProgressSnapshot']
export type LibraryScanStatus =
  components['schemas']['LibraryScanStatusResponse']
export type FsBrowseResponse = components['schemas']['FsBrowseResponse']
export type FsBrowseEntry = components['schemas']['FsBrowseEntry']
export type FolderPlaylistSpec = components['schemas']['FolderPlaylistSpec']
export type LibraryFolderRootSummary =
  components['schemas']['LibraryFolderRootSummary']
export type LibraryFolderItem = components['schemas']['LibraryFolderItem']
export type FolderSongSummary = components['schemas']['FolderSongSummary']
export type LibraryFolderBrowseResponse =
  components['schemas']['LibraryFolderBrowseResponse']
export type PlaylistFileFormat = components['schemas']['PlaylistFileFormat']
export type ExportPathMode = components['schemas']['ExportPathMode']
export type ImportConflictStrategy =
  components['schemas']['ImportConflictStrategy']
export type ImportPreviewEntry = components['schemas']['ImportPreviewEntry']
export type PlaylistImportPreviewResult =
  components['schemas']['PlaylistImportPreviewResult']
export type ServerPlaylistBrowseResponse =
  components['schemas']['ServerPlaylistBrowseResponse']
export type ServerPlaylistFileEntry =
  components['schemas']['ServerPlaylistFileEntry']
export type BatchImportServerDirResponse =
  components['schemas']['BatchImportServerDirResponse']
export type TrackSortBy = components['schemas']['TrackSortBy']
export type SortOrder = components['schemas']['SortOrder']
export type ViewPreferenceRecord = components['schemas']['ViewPreferenceRecord']
export type CustomFontRecord = components['schemas']['CustomFontRecord']
export type CatalogFontItem = components['schemas']['CatalogFontItem']
export type CustomFontListResponse =
  components['schemas']['CustomFontListResponse']
export type UserPreferenceRecord = components['schemas']['UserPreferenceRecord']
export type UserPreferenceResponse =
  components['schemas']['UserPreferenceResponse']
export type LyricsMatchSnippet = components['schemas']['LyricsMatchSnippet']
export type RecognizeAudioResponse =
  components['schemas']['RecognizeAudioResponse']
export type RecognizeMatchItem = components['schemas']['RecognizeMatchItem']
export type RecognizeStatusResponse =
  components['schemas']['RecognizeStatusResponse']
export type CaptureDevicesResponse =
  components['schemas']['CaptureDevicesResponse']
export type LiveRecognizeSnapshot =
  components['schemas']['LiveRecognizeSnapshot']

/** 远程音频流音质档位（与后端 `?quality=` 契约对齐）。 */
export type StreamQuality = 'original' | 'high' | 'balanced' | 'saver'

/** 按需流式转码输出编码封装（与后端 `?format=` 契约对齐）。 */
export type StreamFormat = 'opus' | 'mp3' | 'm4a'

export interface StreamQualityOption {
  value: StreamQuality
  label: string
  shortLabel: string
  bitrate: string
  description: string
}

/** 结合当前浏览器实际流式编码计算出来的精确音质文案。 */
export interface ResolvedStreamQualityLabel {
  /** 短档位名（如「均衡」）。 */
  short: string
  /** 当前浏览器实际编码+码率（如 `Opus 160k` / `MP3 192k` / `无损直出`）。 */
  codecBitrate: string
  /** 下拉框与胶囊直接展示的组合文案（如 `均衡 · Opus 160k`）。 */
  compact: string
}

/** 单曲实际交付信号链路探测结果（来自 `HEAD /api/library/songs/{id}/stream`）。 */
export interface SongStreamSignalProbe {
  mode: string | null
  format: string | null
  quality: string | null
  contentType: string | null
}

/** `/api/system/config` 中 `stream` 段的运行态能力摘要。 */
export interface SystemStreamCapabilities {
  transcode_enabled: boolean
  transcode_available: boolean
  ffmpeg_version: string | null
  transcode_cache_max_bytes: number
  transcode_max_concurrency: number
  supported_qualities: StreamQuality[]
  supported_formats: StreamFormat[]
  default_format: StreamFormat | null
}

export interface SongStreamUrlOptions {
  /** 偏好流式编码格式（仅在非 `original` 档位下附带）。 */
  format?: StreamFormat
  /** 可选起播时间偏移（秒，> 0 时用于实时流尚未落盘前的快速 Seek）。 */
  offsetSeconds?: number
  /** 可选曲目版本指纹（源音频 `file_mtime` 秒数）；附带后服务端对完整流放宽浏览器原生缓存有效期。 */
  version?: string | number | null
}
