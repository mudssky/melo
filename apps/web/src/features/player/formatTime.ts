/**
 * 将秒数格式化为 `m:ss` / `h:mm:ss` 时间码。
 *
 * @param totalSeconds 总秒数（可小数，向下取整展示）
 * @returns 等宽友好的时间字符串
 */
export function formatTime(totalSeconds: number): string {
  if (!Number.isFinite(totalSeconds) || totalSeconds < 0) {
    return '0:00'
  }
  const whole = Math.floor(totalSeconds)
  const hours = Math.floor(whole / 3600)
  const minutes = Math.floor((whole % 3600) / 60)
  const seconds = whole % 60
  const sec = String(seconds).padStart(2, '0')
  if (hours > 0) {
    return `${hours}:${String(minutes).padStart(2, '0')}:${sec}`
  }
  return `${minutes}:${sec}`
}
