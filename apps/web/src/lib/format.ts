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
