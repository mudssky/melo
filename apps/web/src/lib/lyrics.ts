export interface TimedLyricLine {
  timestampSeconds: number
  text: string
}

/**
 * 根据当前播放秒数定位激活的时间轴歌词索引。
 *
 * # 参数
 * - `lines`：已按时间升序排列的歌词行
 * - `positionSeconds`：当前播放位置（秒）
 *
 * # 返回值
 * - `number`：当前激活行下标；空数组时返回 `-1`
 */
export function findActiveLyricIndex(
  lines: readonly TimedLyricLine[],
  positionSeconds: number,
): number {
  if (lines.length === 0) {
    return -1
  }
  const pos = Math.max(0, positionSeconds) + 0.18
  let active = 0
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i]
    if (line && line.timestampSeconds <= pos) {
      active = i
    } else {
      break
    }
  }
  return active
}

/**
 * 将纯文本或原始 LRC 文本归一化为时间轴行数组。
 *
 * # 参数
 * - `raw`：原始歌词文本
 *
 * # 返回值
 * - `TimedLyricLine[]`：解析后的时间轴数组
 */
export function parseRawLrc(raw: string | null | undefined): TimedLyricLine[] {
  if (!raw) return []
  const timed: TimedLyricLine[] = []
  const pattern = /^\[(\d+):(\d+(?:\.\d+)?)\]\s*(.*)$/
  for (const line of raw.split(/\r?\n/)) {
    const matched = line.trim().match(pattern)
    if (matched) {
      const mins = Number(matched[1])
      const secs = Number(matched[2])
      const text = (matched[3] ?? '').trim()
      if (text) {
        timed.push({ timestampSeconds: mins * 60 + secs, text })
      }
    }
  }
  timed.sort((a, b) => a.timestampSeconds - b.timestampSeconds)
  return timed
}
