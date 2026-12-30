/** 冷却时间内最多自动刷新一次，防止离线或服务端不可达时陷入无限刷新循环。 */
export const CHUNK_RELOAD_COOLDOWN_MS = 15_000
export const CHUNK_RELOAD_STORAGE_KEY = 'melo.v2.chunkReloadAt'

/**
 * 判断错误是否属于热部署后旧版 JS/CSS 懒加载分包失效引起的加载失败。
 *
 * # 参数
 * - `error`：捕获到的未知错误对象或字符串
 *
 * # 返回值
 * - `boolean`：命中分包加载失败特征时为 `true`
 */
export function isChunkLoadError(error: unknown): boolean {
  const message =
    error instanceof Error
      ? `${error.name} ${error.message}`
      : typeof error === 'string'
        ? error
        : ''
  if (!message) return false
  return /Failed to fetch dynamically imported module|Importing a module script failed|error loading dynamically imported module|ChunkLoadError|Unable to preload CSS/i.test(
    message,
  )
}

/**
 * 执行带冷却时间防死循环保护的一次性页面刷新：
 * - 若距上次自动刷新已超过 `cooldownMs`（默认 15s），记录当前时间戳并触发 `reload()`，返回 `true`；
 * - 若冷却期内已刷新过，则拒绝再次自动刷新（返回 `false`），交由 ErrorBoundary 展示手动恢复界面。
 *
 * # 参数
 * - `storage`：用于记录刷新时间戳的存储（通常为 `window.sessionStorage`）
 * - `reload`：触发页面重载的回调
 * - `nowMs`：当前 Unix 毫秒时间戳
 * - `cooldownMs`：防死循环冷却窗口（毫秒）
 *
 * # 返回值
 * - `boolean`：是否已触发自动刷新
 */
export function tryOneShotChunkReload(
  storage: Pick<Storage, 'getItem' | 'setItem'> | null | undefined,
  reload: () => void,
  nowMs = Date.now(),
  cooldownMs = CHUNK_RELOAD_COOLDOWN_MS,
): boolean {
  try {
    const raw = storage?.getItem(CHUNK_RELOAD_STORAGE_KEY)
    const lastAt = raw ? Number(raw) : 0
    if (Number.isFinite(lastAt) && lastAt > 0 && nowMs - lastAt < cooldownMs) {
      return false
    }
    storage?.setItem(CHUNK_RELOAD_STORAGE_KEY, String(nowMs))
  } catch {
    // 隐私模式或受限环境禁用 sessionStorage 时直接放弃自动重载，避免无限循环
    return false
  }
  reload()
  return true
}

/**
 * 在浏览器全局注册 Vite 懒加载分包失效监听（`vite:preloadError`）：
 * 服务端热部署新版单二进制导致旧 hash 分包 404 时，自动执行一次无感刷新拉取最新入口，
 * 避免旧标签页点开懒加载弹窗时直接白屏。
 *
 * # 参数
 * - 无
 *
 * # 返回值
 * - `() => void`：注销监听的清理函数
 */
export function registerChunkPreloadRecovery(): () => void {
  if (typeof window === 'undefined') {
    return () => {}
  }
  const onPreloadError = (event: Event) => {
    const reloaded = tryOneShotChunkReload(window.sessionStorage, () => {
      window.location.reload()
    })
    if (reloaded) {
      event.preventDefault()
    }
  }
  window.addEventListener('vite:preloadError', onPreloadError)
  return () => {
    window.removeEventListener('vite:preloadError', onPreloadError)
  }
}
