import { describe, expect, it } from 'vitest'
import { findActiveLyricIndex, parseRawLrc } from './lyrics'

describe('lyrics 时间轴解析与同步定位', () => {
  it('按时间升序解析标准 LRC 文本并忽略空行', () => {
    const parsed = parseRawLrc(
      '[01:02.40]第二句\n[00:14.20]第一句\n[00:20.00]   \n普通文本',
    )
    expect(parsed).toHaveLength(2)
    expect(parsed[0]).toEqual({ timestampSeconds: 14.2, text: '第一句' })
    expect(parsed[1]).toEqual({ timestampSeconds: 62.4, text: '第二句' })
  })

  it('根据当前播放秒数准确定位高亮歌词行', () => {
    const lines = [
      { timestampSeconds: 0, text: '前奏' },
      { timestampSeconds: 16, text: '好想念' },
      { timestampSeconds: 34, text: '那一天 那一面 那个夏天' },
    ]
    expect(findActiveLyricIndex(lines, 5)).toBe(0)
    expect(findActiveLyricIndex(lines, 34)).toBe(2)
    expect(findActiveLyricIndex([], 10)).toBe(-1)
  })
})
