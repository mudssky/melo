import { getBaseUrl } from './client'

/** 播放器快照 WebSocket 路径。 */
export const PLAYER_WS_PATH = '/api/ws/player'

/** 初始重连延迟（毫秒）。 */
export const WS_RECONNECT_BASE_MS = 500

/** 最大重连延迟（毫秒）。 */
export const WS_RECONNECT_MAX_MS = 15_000

/**
 * 将 HTTP baseURL 转成 WebSocket URL。
 *
 * 开发态 base 为空时走当前页面 origin（Vite proxy）。
 *
 * @param path WS 路径，默认播放器频道
 * @returns 可连接的 ws(s) URL
 */
export function resolveWsUrl(path: string = PLAYER_WS_PATH): string {
  const normalized = path.startsWith('/') ? path : `/${path}`
  const base = getBaseUrl()

  if (!base) {
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    return `${protocol}//${window.location.host}${normalized}`
  }

  try {
    const url = new URL(base)
    url.protocol = url.protocol === 'https:' ? 'wss:' : 'ws:'
    url.pathname = normalized
    url.search = ''
    url.hash = ''
    return url.toString()
  } catch {
    // base 非法时退回相对路径（让浏览器按当前 origin 解析）
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    return `${protocol}//${window.location.host}${normalized}`
  }
}

/**
 * 计算指数退避重连延迟。
 *
 * @param attempt 从 0 开始的失败次数
 * @param baseMs 基础延迟
 * @param maxMs 上限
 * @returns 延迟毫秒数
 */
export function computeReconnectDelay(
  attempt: number,
  baseMs: number = WS_RECONNECT_BASE_MS,
  maxMs: number = WS_RECONNECT_MAX_MS,
): number {
  const exp = Math.min(maxMs, baseMs * 2 ** Math.max(0, attempt))
  // 轻微抖动，避免多标签同时重连
  const jitter = Math.floor(Math.random() * Math.min(250, baseMs))
  return Math.min(maxMs, exp + jitter)
}

/** WebSocket 生命周期回调。 */
export type PlayerWsHandlers = {
  /** 连接成功。 */
  onOpen?: () => void
  /** 收到文本帧（已是 JSON 字符串）。 */
  onMessage: (raw: string) => void
  /** 连接关闭或失败。 */
  onClose?: () => void
  /** 底层错误。 */
  onError?: (error: Event) => void
}

/** 可停止的 WS 会话句柄。 */
export type PlayerWsSession = {
  /** 主动关闭并停止重连。 */
  close: () => void
}

/**
 * 建立带指数退避自动重连的播放器 WebSocket。
 *
 * @param handlers 生命周期回调
 * @param options 可选覆盖 path / WebSocket 构造器（测试注入）
 * @returns 会话句柄
 */
export function connectPlayerWs(
  handlers: PlayerWsHandlers,
  options?: {
    /** WS 路径 */
    path?: string
    /** 可注入的 WebSocket 实现 */
    WebSocketImpl?: typeof WebSocket
  },
): PlayerWsSession {
  const WebSocketImpl = options?.WebSocketImpl ?? WebSocket
  const path = options?.path ?? PLAYER_WS_PATH

  let socket: WebSocket | null = null
  let closedByUser = false
  let attempt = 0
  let reconnectTimer: ReturnType<typeof setTimeout> | null = null

  /**
   * 清理重连定时器。
   *
   * @returns 无
   */
  const clearReconnectTimer = (): void => {
    if (reconnectTimer !== null) {
      clearTimeout(reconnectTimer)
      reconnectTimer = null
    }
  }

  /**
   * 安排下一次重连。
   *
   * @returns 无
   */
  const scheduleReconnect = (): void => {
    if (closedByUser) {
      return
    }
    clearReconnectTimer()
    const delay = computeReconnectDelay(attempt)
    attempt += 1
    reconnectTimer = setTimeout(() => {
      open()
    }, delay)
  }

  /**
   * 打开（或重开）连接。
   *
   * @returns 无
   */
  const open = (): void => {
    if (closedByUser) {
      return
    }

    clearReconnectTimer()

    try {
      socket = new WebSocketImpl(resolveWsUrl(path))
    } catch {
      handlers.onClose?.()
      scheduleReconnect()
      return
    }

    socket.addEventListener('open', () => {
      attempt = 0
      handlers.onOpen?.()
    })

    socket.addEventListener('message', (event: MessageEvent<string>) => {
      if (typeof event.data === 'string') {
        handlers.onMessage(event.data)
      }
    })

    socket.addEventListener('error', (event) => {
      handlers.onError?.(event)
    })

    socket.addEventListener('close', () => {
      handlers.onClose?.()
      scheduleReconnect()
    })
  }

  open()

  return {
    close: () => {
      closedByUser = true
      clearReconnectTimer()
      if (socket && socket.readyState < WebSocket.CLOSING) {
        socket.close()
      }
      socket = null
    },
  }
}
