/**
 * 将数值钳制到 `[min, max]` 闭区间内。
 *
 * # 参数
 * - `value`：待钳制数值
 * - `min`：下界
 * - `max`：上界
 *
 * # 返回值
 * - `number`：钳制后的数值
 */
export function clamp(value: number, min: number, max: number): number {
  return Math.max(min, Math.min(max, value))
}

/**
 * 将秒数格式化为 `mm:ss` 时间戳。
 *
 * # 参数
 * - `seconds`：秒数（可为 null / undefined / NaN）
 *
 * # 返回值
 * - `string`：格式化后的 `mm:ss` 文本或 `--:--`
 */
export function formatDuration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds < 0) {
    return '--:--'
  }
  const total = Math.floor(seconds)
  const mins = Math.floor(total / 60)
  const secs = total % 60
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
}

export interface FormatBytesOptions {
  /** 无效/空值时的兜底文案（默认 `'0 B'`）。 */
  emptyLabel?: string
  /** GB 档保留小数位（默认 `2`）。 */
  gbDecimals?: number
  /** KB 档保留小数位（默认 `1`，传入 `0` 时输出整数 KB）。 */
  kbDecimals?: number
}

/**
 * 将字节数格式化为人类可读体积（`B / KB / MB / GB`）。
 *
 * # 参数
 * - `bytes`：字节数
 * - `options`：可选展示精度与空值文案配置
 *
 * # 返回值
 * - `string`：格式化后的体积字符串
 */
export function formatBytes(
  bytes: number | null | undefined,
  options?: FormatBytesOptions,
): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) {
    return options?.emptyLabel ?? '0 B'
  }
  if (bytes < 1024) return `${Math.round(bytes)} B`
  const kb = bytes / 1024
  if (kb < 1024) return `${kb.toFixed(options?.kbDecimals ?? 1)} KB`
  const mb = kb / 1024
  if (mb < 1024) return `${mb.toFixed(1)} MB`
  return `${(mb / 1024).toFixed(options?.gbDecimals ?? 2)} GB`
}

/**
 * 从未知异常对象安全提取可读错误消息，统一替代散落的 `err instanceof Error ? err.message : String(err)`。
 *
 * # 参数
 * - `err`：捕获到的未知错误
 * - `fallback`：当消息为空时的兜底文案
 *
 * # 返回值
 * - `string`：错误消息文本
 */
export function getErrorMessage(err: unknown, fallback = '未知错误'): string {
  if (err instanceof Error && err.message.trim()) {
    return err.message
  }
  const text = typeof err === 'string' ? err.trim() : String(err ?? '').trim()
  return text || fallback
}

/** 默认允许上传的封面图片大小上限（10 MiB）。 */
export const MAX_COVER_IMAGE_BYTES = 10 * 1024 * 1024

/**
 * 读取本地图片文件为 Base64 Data URL（内置体积上限校验）。
 *
 * # 参数
 * - `file`：用户选择的图片文件
 * - `maxBytes`：允许的最大字节数（默认 10 MiB）
 *
 * # 返回值
 * - `Promise<string>`：图片 Data URL 字符串
 */
export function readImageFileAsDataUrl(
  file: File,
  maxBytes = MAX_COVER_IMAGE_BYTES,
): Promise<string> {
  if (file.size > maxBytes) {
    const limitMb = Math.round(maxBytes / (1024 * 1024))
    return Promise.reject(new Error(`封面图片体积不能超过 ${limitMb} MB`))
  }
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      if (typeof reader.result === 'string') {
        resolve(reader.result)
      } else {
        reject(new Error('读取图片文件失败'))
      }
    }
    reader.onerror = () => reject(new Error('读取图片文件失败'))
    reader.readAsDataURL(file)
  })
}

/**
 * 触发浏览器下载内存 `Blob` 文件，并延时释放 ObjectURL 避免部分浏览器下载截断。
 *
 * # 参数
 * - `blob`：待下载的二进制对象
 * - `filename`：建议保存文件名
 *
 * # 返回值
 * - 无
 */
export function triggerBlobDownload(blob: Blob, filename: string): void {
  const objectUrl = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = objectUrl
  link.download = filename
  document.body.appendChild(link)
  link.click()
  link.remove()
  window.setTimeout(() => URL.revokeObjectURL(objectUrl), 1000)
}

/**
 * 基于文本生成稳定的柔和封面渐变色（无封面图时兜底使用）。
 *
 * # 参数
 * - `seed`：曲名或专辑名
 *
 * # 返回值
 * - `string`：CSS linear-gradient 表达式
 */
export function coverFallbackGradient(seed: string): string {
  const palettes = [
    'linear-gradient(145deg, #277da1, #1b4965)',
    'linear-gradient(145deg, #7f4f24, #432818)',
    'linear-gradient(145deg, #2a6f68, #143634)',
    'linear-gradient(145deg, #4a4e69, #22223b)',
    'linear-gradient(145deg, #6c464f, #352229)',
    'linear-gradient(145deg, #355070, #1d2d44)',
  ]
  let hash = 0
  for (let i = 0; i < seed.length; i += 1) {
    hash = (hash * 31 + seed.charCodeAt(i)) >>> 0
  }
  return palettes[hash % palettes.length] ?? palettes[0]
}
