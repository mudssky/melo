/**
 * Melo daemon HTTP API 的 TypeScript 类型。
 * 手抄自 docs/openapi/melo.openapi.json（health/status/queue/player）。
 */

/** HTTP API 统一响应壳。 */
export type ApiResponse<T> = {
  /** 业务错误码，`0` 表示成功。 */
  code: number
  /** 对调用方稳定的文本消息。 */
  msg: string
  /** 实际业务数据；失败时可能缺失。 */
  data?: T
}

/** 健康检查响应。 */
export type HealthResponse = {
  /** 服务状态。 */
  status: string
  /** 当前实例 ID。 */
  instance_id: string
}

/** daemon 系统状态响应。 */
export type DaemonStatusResponse = {
  /** 当前实例 ID。 */
  instance_id: string
  /** 当前进程 ID。 */
  pid: number
  /** daemon 启动时间。 */
  started_at: string
  /** 当前 Melo 版本。 */
  version: string
  /** 当前后端名。 */
  backend: string
  /** 固定日志文件路径。 */
  log_path: string
  /** 是否已收到关闭请求。 */
  shutdown_requested: boolean
}

/** 对外暴露的播放器错误信息。 */
export type PlayerErrorInfo = {
  /** 稳定错误码。 */
  code: string
  /** 面向用户或调用方的错误说明。 */
  message: string
}

/** 当前正在播放的歌曲摘要。 */
export type NowPlayingSong = {
  /** 歌曲 ID。 */
  song_id: number
  /** 标题。 */
  title: string
  /** 时长（秒）。 */
  duration_seconds?: number | null
}

/** 播放队列中的单项。 */
export type QueueItem = {
  /** 歌曲 ID。 */
  song_id: number
  /** 文件路径。 */
  path: string
  /** 标题。 */
  title: string
  /** 时长（秒）。 */
  duration_seconds?: number | null
}

/** 对外暴露的播放器状态快照。 */
export type PlayerSnapshot = {
  /** 当前激活的播放后端名称。 */
  backend_name: string
  /** 后端自动回退等提示。 */
  backend_notice?: string | null
  /** 当前歌曲。 */
  current_song?: NowPlayingSong | null
  /** 是否存在下一首。 */
  has_next: boolean
  /** 是否存在上一首。 */
  has_prev: boolean
  /** 最近一次对外可见错误。 */
  last_error?: PlayerErrorInfo | null
  /** 当前是否静音。 */
  muted: boolean
  /** 播放状态。 */
  playback_state: string
  /** 当前播放进度占比，范围在 `0.0..=1.0`。 */
  position_fraction?: number | null
  /** 当前播放进度秒数。 */
  position_seconds?: number | null
  /** 当前队列索引。 */
  queue_index?: number | null
  /** 队列总长度。 */
  queue_len: number
  /** 队列标题预览，按当前播放顺序排列。 */
  queue_preview: string[]
  /** 当前循环模式。 */
  repeat_mode: string
  /** 当前是否开启随机播放。 */
  shuffle_enabled: boolean
  /** 快照版本号。 */
  version: number
  /** 当前音量百分比。 */
  volume_percent: number
}
