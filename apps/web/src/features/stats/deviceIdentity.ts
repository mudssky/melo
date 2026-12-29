import {
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  isTauriDesktop,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'

const DEVICE_ID_STORAGE_KEY = 'melo.v2.deviceId'

export type RecordPlayEventPayload =
  components['schemas']['RecordPlayEventInput']

export interface LocalDeviceIdentity {
  deviceId: string
  defaultName: string
  clientKind: 'web' | 'tauri'
  platform: string
  userAgent: string
}

/**
 * 解析 User-Agent 得出人类易读的默认设备名称（如 `Edge · Windows`、`Chrome · macOS`、`Tauri · Linux`）。
 *
 * # 参数
 * - `userAgent`：浏览器 User-Agent 字符串
 * - `tauri`：是否处于 Tauri 桌面端壳内
 *
 * # 返回值
 * - `{ defaultName: string; platform: string; clientKind: 'web' | 'tauri' }`
 */
export function detectDeviceMeta(
  userAgent: string,
  tauri: boolean,
): { defaultName: string; platform: string; clientKind: 'web' | 'tauri' } {
  const ua = userAgent || ''
  let platform = 'Desktop'
  if (/iPhone|iPad|iPod/i.test(ua)) platform = 'iOS'
  else if (/Android/i.test(ua)) platform = 'Android'
  else if (/Windows/i.test(ua)) platform = 'Windows'
  else if (/Macintosh|Mac OS X/i.test(ua)) platform = 'macOS'
  else if (/Linux/i.test(ua)) platform = 'Linux'

  if (tauri) {
    return {
      defaultName: `Melo Desktop · ${platform}`,
      platform,
      clientKind: 'tauri',
    }
  }

  let browser = 'Browser'
  if (/Edg\//i.test(ua)) browser = 'Edge'
  else if (/OPR\/|Opera/i.test(ua)) browser = 'Opera'
  else if (/Firefox\//i.test(ua)) browser = 'Firefox'
  else if (/Chrome\//i.test(ua) && !/Chromium/i.test(ua)) browser = 'Chrome'
  else if (/Safari\//i.test(ua)) browser = 'Safari'

  return {
    defaultName: `${browser} · ${platform}`,
    platform,
    clientKind: 'web',
  }
}

function generateDeviceId(): string {
  if (
    typeof crypto !== 'undefined' &&
    typeof crypto.randomUUID === 'function'
  ) {
    return `dev-${crypto.randomUUID()}`
  }
  return `dev-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

/**
 * 读取或生成本机持久化的稳定设备身份标识。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `LocalDeviceIdentity`：包含稳定 `deviceId`、自动识别的默认名、客户端类型与平台
 */
export function getLocalDeviceIdentity(): LocalDeviceIdentity {
  const tauri = isTauriDesktop()
  const ua = typeof navigator !== 'undefined' ? (navigator.userAgent ?? '') : ''
  const meta = detectDeviceMeta(ua, tauri)

  if (typeof window === 'undefined') {
    return {
      deviceId: 'dev-ssr',
      ...meta,
      userAgent: ua,
    }
  }

  let deviceId = window.localStorage.getItem(DEVICE_ID_STORAGE_KEY)?.trim()
  if (!deviceId) {
    deviceId = generateDeviceId()
    try {
      window.localStorage.setItem(DEVICE_ID_STORAGE_KEY, deviceId)
    } catch {
      // 忽略受限存储
    }
  }

  return {
    deviceId,
    ...meta,
    userAgent: ua,
  }
}

let deviceRegisteredPromise: Promise<void> | null = null

/**
 * 在应用启动时静默登记当前设备（幂等，已有自定义昵称不会被覆盖）。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `Promise<void>`
 */
export function ensureLocalDeviceRegistered(): Promise<void> {
  if (deviceRegisteredPromise) return deviceRegisteredPromise
  const id = getLocalDeviceIdentity()
  const api = createApiClient()
  deviceRegisteredPromise = api
    .PUT('/api/devices/{device_id}', {
      params: { path: { device_id: id.deviceId } },
      body: {
        default_name: id.defaultName,
        client_kind: id.clientKind,
        platform: id.platform,
        user_agent: id.userAgent,
      },
    })
    .then(() => undefined)
    .catch(() => {
      deviceRegisteredPromise = null
    })
  return deviceRegisteredPromise
}

/** 首次心跳落库阈值（秒）：与后端有效播放口径解耦，用于尽早持久化当前会话防断电/崩溃丢数。 */
export const LISTENING_HEARTBEAT_INITIAL_SECONDS = 15
/** 首次落库后的周期心跳同步步进（秒）。 */
export const LISTENING_HEARTBEAT_INTERVAL_SECONDS = 30
/** 暂停触发增量同步时的最小新增秒数，避免高频点暂停产生多余写入。 */
export const LISTENING_SYNC_MIN_DELTA_SECONDS = 2

export interface PlayEventReportResult {
  ok: boolean
  eventId: number | null
}

/**
 * 判断当前播放会话在指定时机是否需要向后端同步收听进度（纯函数，与后端有效播放阈值彻底解耦）。
 *
 * # 参数
 * - `params.listenedSeconds`：本次会话累计真实收听秒数
 * - `params.hasEventId`：当前会话是否已经落库拿到 `event_id`
 * - `params.lastSyncedSeconds`：上一次成功同步时的收听秒数
 * - `params.reason`：触发原因（`tick` 周期巡检 / `pause` 暂停 / `finalize` 切歌·播完·离页）
 * - `params.naturallyEnded`：是否自然播完至曲尾
 *
 * # 返回值
 * - `boolean`：`true` 表示应发起新建或原地更新请求
 */
export function shouldSyncListeningHeartbeat(params: {
  listenedSeconds: number
  hasEventId: boolean
  lastSyncedSeconds: number
  reason: 'tick' | 'pause' | 'finalize'
  naturallyEnded?: boolean
}): boolean {
  const {
    listenedSeconds,
    hasEventId,
    lastSyncedSeconds,
    reason,
    naturallyEnded,
  } = params
  if (reason === 'finalize') {
    return Boolean(naturallyEnded) || hasEventId || listenedSeconds >= 1.5
  }
  if (reason === 'pause') {
    if (hasEventId) {
      return (
        listenedSeconds - lastSyncedSeconds >= LISTENING_SYNC_MIN_DELTA_SECONDS
      )
    }
    return listenedSeconds >= LISTENING_HEARTBEAT_INITIAL_SECONDS
  }
  if (!hasEventId) {
    return listenedSeconds >= LISTENING_HEARTBEAT_INITIAL_SECONDS
  }
  return (
    listenedSeconds - lastSyncedSeconds >= LISTENING_HEARTBEAT_INTERVAL_SECONDS
  )
}

/**
 * 上报单次听歌播放事件至后端（支持 `event_id` 原地更新与离页 `keepalive` 可靠送达）。
 *
 * # 参数
 * - `payload`：播放事件详情（传入 `event_id` 时原地更新对应会话记录）
 * - `keepalive`：是否在页面卸载阶段启用 fetch keepalive
 *
 * # 返回值
 * - `Promise<PlayEventReportResult>`：是否成功送达及后端事件 ID
 */
export async function reportPlayEvent(
  payload: Omit<
    RecordPlayEventPayload,
    | 'device_id'
    | 'device_default_name'
    | 'client_kind'
    | 'platform'
    | 'user_agent'
  >,
  keepalive = false,
): Promise<PlayEventReportResult> {
  const identity = getLocalDeviceIdentity()
  const body: RecordPlayEventPayload = {
    ...payload,
    device_id: identity.deviceId,
    device_default_name: identity.defaultName,
    client_kind: identity.clientKind,
    platform: identity.platform,
    user_agent: identity.userAgent,
  }

  if (keepalive && typeof fetch === 'function') {
    try {
      const base = getApiBaseUrl()
      const token = getApiToken()
      const headers: Record<string, string> = {
        'Content-Type': 'application/json',
      }
      if (token) headers.Authorization = `Bearer ${token}`
      const resp = await fetch(`${base}/api/stats/play-events`, {
        method: 'POST',
        headers,
        body: JSON.stringify(body),
        credentials: 'include',
        keepalive: true,
      })
      return { ok: resp.ok, eventId: payload.event_id ?? null }
    } catch {
      return { ok: false, eventId: payload.event_id ?? null }
    }
  }

  try {
    const api = createApiClient()
    const resp = await api.POST('/api/stats/play-events', { body })
    const saved = unwrapApiData(resp)
    return { ok: true, eventId: saved.id }
  } catch {
    return { ok: false, eventId: payload.event_id ?? null }
  }
}

/**
 * 格式化累计收听秒数为人类易读的时长文案（如 `3 小时 18 分` / `42 分钟` / `35 秒`）。
 */
export function formatListenedDuration(seconds: number): string {
  const safe = Math.max(0, Math.round(seconds))
  if (safe < 60) return `${safe} 秒`
  const totalMinutes = Math.floor(safe / 60)
  if (totalMinutes < 60) {
    const remSec = safe % 60
    return remSec > 0 && totalMinutes < 5
      ? `${totalMinutes} 分 ${remSec} 秒`
      : `${totalMinutes} 分钟`
  }
  const hours = Math.floor(totalMinutes / 60)
  const mins = totalMinutes % 60
  return mins > 0 ? `${hours} 小时 ${mins} 分` : `${hours} 小时`
}

/**
 * 格式化 UTC RFC3339 时间戳为本机易读日期时间（如 `2026-12-29 21:35`）。
 */
export function formatLocalDateTime(iso: string | null | undefined): string {
  if (!iso) return '—'
  const date = new Date(iso)
  if (Number.isNaN(date.getTime())) return iso
  const pad = (n: number) => String(n).padStart(2, '0')
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`
}
