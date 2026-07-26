import { getBaseUrl, getStoredApiToken } from './client'

/** 播放器快照 WebSocket 路径。 */
export const PLAYER_WS_PATH = '/api/ws/player'

/** 媒体库事件 WebSocket 路径。 */
export const LIBRARY_WS_PATH = '/api/ws/library'

/** 歌单事件 WebSocket 路径。 */
export const PLAYLISTS_WS_PATH = '/api/ws/playlists'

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

  let url: string
  if (!base) {
    const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
    url = `${protocol}//${window.location.host}${normalized}`
  } else {
    try {
      const httpUrl = new URL(base)
      const wsProtocol = httpUrl.protocol === 'https:' ? 'wss:' : 'ws:'
      url = `${wsProtocol}//${httpUrl.host}${normalized}`
    } catch {
      const protocol = window.location.protocol === 'https:' ? 'wss:' : 'ws:'
      url = `${protocol}//${window.location.host}${normalized}`
    }
  }

  // 浏览器 WebSocket 无法自定义 Authorization；与 daemon WS query token 对齐
  const token = getStoredApiToken()
  if (!token) {
    return url
  }
  const sep = url.includes('?') ? '&' : '?'
  return `${url}${sep}token=${encodeURIComponent(token)}`
}

/**
 * 计算指数退避重连延迟。
 *
 * @param attempt 已失败次数（从 0 起）
 * @param baseMs 基础延迟
 * @param maxMs 上限
 * @returns 带 jitter 的延迟毫秒
 */
export function computeReconnectDelay(
  attempt: number,
  baseMs: number = WS_RECONNECT_BASE_MS,
  maxMs: number = WS_RECONNECT_MAX_MS,
): number {
  const exp = Math.min(maxMs, baseMs * 2 ** Math.max(0, attempt))
  const jitter = exp * 0.2 * Math.random()
  return Math.min(maxMs, exp + jitter)
}

/** JSON 文本帧 WebSocket 生命周期回调。 */
export type JsonWsHandlers = {
  /** 连接成功。 */
  onOpen?: () => void
  /** 收到文本帧（已是 JSON 字符串）。 */
  onMessage: (raw: string) => void
  /** 连接关闭或失败。 */
  onClose?: () => void
  /** 底层错误。 */
  onError?: (error: Event) => void
}

/** 播放器 WS 回调（与 JsonWsHandlers 同形，保留历史导出名）。 */
export type PlayerWsHandlers = JsonWsHandlers

/** 可停止的 WS 会话句柄。 */
export type JsonWsSession = {
  /** 主动关闭并停止重连。 */
  close: () => void
}

/** 播放器 WS 会话句柄（与 JsonWsSession 同形）。 */
export type PlayerWsSession = JsonWsSession

/**
 * 建立带指数退避自动重连的 JSON WebSocket。
 *
 * @param path WS 路径
 * @param handlers 生命周期回调
 * @param options 可选 WebSocket 构造器（测试注入）
 * @returns 会话句柄
 */
export function connectJsonWs(
  path: string,
  handlers: JsonWsHandlers,
  options?: {
    /** 可注入的 WebSocket 实现 */
    WebSocketImpl?: typeof WebSocket
  },
): JsonWsSession {
  const WebSocketImpl = options?.WebSocketImpl ?? WebSocket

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

/**
 * 建立带指数退避自动重连的播放器 WebSocket。
 *
 * @param handlers 生命周期回调
 * @param options 可选覆盖 path / WebSocket 构造器（测试注入）
 * @returns 会话句柄
 */
export function connectPlayerWs(
  handlers: JsonWsHandlers,
  options?: {
    /** WS 路径 */
    path?: string
    /** 可注入的 WebSocket 实现 */
    WebSocketImpl?: typeof WebSocket
  },
): JsonWsSession {
  if (options?.WebSocketImpl) {
    return connectJsonWs(options.path ?? PLAYER_WS_PATH, handlers, {
      WebSocketImpl: options.WebSocketImpl,
    })
  }
  return connectJsonWs(options?.path ?? PLAYER_WS_PATH, handlers)
}

/**
 * 订阅媒体库变更事件。
 *
 * @param handlers 生命周期回调
 * @param options 可注入 WebSocket
 * @returns 会话句柄
 */
export function connectLibraryWs(
  handlers: JsonWsHandlers,
  options?: {
    /** 可注入的 WebSocket 实现 */
    WebSocketImpl?: typeof WebSocket
  },
): JsonWsSession {
  return connectJsonWs(LIBRARY_WS_PATH, handlers, options)
}

/**
 * 订阅歌单变更事件。
 *
 * @param handlers 生命周期回调
 * @param options 可注入 WebSocket
 * @returns 会话句柄
 */
export function connectPlaylistWs(
  handlers: JsonWsHandlers,
  options?: {
    /** 可注入的 WebSocket 实现 */
    WebSocketImpl?: typeof WebSocket
  },
): JsonWsSession {
  return connectJsonWs(PLAYLISTS_WS_PATH, handlers, options)
}
