import { describe, expect, it } from 'vitest'
import {
  computeWordProgress,
  findActiveLyricIndex,
  parseRawLrc,
  parseRichLyrics,
} from './lyrics'

describe('lyrics 时间轴解析与逐字进度计算', () => {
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

  it('通过 AMLL 解析增强型逐字 LRC 并保留真实逐字时间轴', () => {
    const elrc =
      '[00:10.00]<00:10.00>是<00:10.40>不<00:10.80>是<00:11.20>我<00:11.60>正<00:12.00>好<00:12.60>'
    const lines = parseRichLyrics(elrc)
    expect(lines).toHaveLength(1)
    const first = lines[0]
    expect(first?.isWordSynced).toBe(true)
    expect(first?.text).toBe('是不是我正好')
    expect(first?.words.length).toBeGreaterThanOrEqual(6)
    expect(first?.words[0]?.startTime).toBeCloseTo(10.0, 2)
    expect(first?.words[1]?.startTime).toBeCloseTo(10.4, 2)
  })

  it('普通行级 LRC 自动估算平滑逐字区间并合并同时间戳翻译行', () => {
    const lrc = [
      '[00:10.00]Hello world',
      '[00:10.00]你好世界',
      '[00:30.00]下一句歌词',
    ].join('\n')
    const lines = parseRichLyrics(lrc)
    expect(lines).toHaveLength(2)
    expect(lines[0]?.text).toBe('Hello world')
    expect(lines[0]?.translatedText).toBe('你好世界')
    expect(lines[0]?.isWordSynced).toBe(false)
    expect(lines[0]?.words.length).toBeGreaterThanOrEqual(2)
    // 即使与下一句间隔 20 秒（大间奏），估算扫字也不会被拉长到 20 秒
    expect((lines[0]?.endTime ?? 99) - (lines[0]?.startTime ?? 0)).toBeLessThan(
      6,
    )
  })

  it('准确计算逐字覆盖进度（0..1）', () => {
    const word = { word: '光', startTime: 10, endTime: 12 }
    expect(computeWordProgress(word, 9.5)).toBe(0)
    expect(computeWordProgress(word, 11)).toBeCloseTo(0.5, 4)
    expect(computeWordProgress(word, 12.2)).toBe(1)
  })

  it('解析 KRC / 汽水逐字歌词并自动合并同时间戳译文行', () => {
    const krc = [
      '[12340,2600]<0,400,0>故<400,450,0>事<850,500,0>的<1350,600,0>小<1950,650,0>黄花',
      '[00:12.34]Little yellow flower of the story',
      '[16000,1800]<0,600,0>从<600,600,0>出<1200,600,0>生',
    ].join('\n')
    const lines = parseRichLyrics(krc)
    expect(lines).toHaveLength(2)
    expect(lines[0]?.isWordSynced).toBe(true)
    expect(lines[0]?.text).toBe('故事的小黄花')
    expect(lines[0]?.translatedText).toBe('Little yellow flower of the story')
    expect(lines[0]?.words).toHaveLength(5)
    expect(lines[0]?.words[0]?.startTime).toBeCloseTo(12.34, 2)
    expect(lines[0]?.words[1]?.startTime).toBeCloseTo(12.74, 2)
    expect(lines[1]?.text).toBe('从出生')
    expect(lines[1]?.isWordSynced).toBe(true)
  })

  it('解析 YRC 逐字歌词并合并附带的 LRC 双语译文行', () => {
    const yrcWithTrans = [
      '[12010,2000](12010,500,0)晴(12510,500,0)天',
      '[00:12.00]Sunny Day',
      '[16000,1500](16000,700,0)刮(16700,800,0)风',
    ].join('\n')
    const lines = parseRichLyrics(yrcWithTrans)
    expect(lines).toHaveLength(2)
    expect(lines[0]?.isWordSynced).toBe(true)
    expect(lines[0]?.text).toBe('晴天')
    expect(lines[0]?.translatedText).toBe('Sunny Day')
    expect(lines[1]?.text).toBe('刮风')
  })

  it('解析 QRC 逐字歌词并合并附带的 LRC 双语译文行', () => {
    const qrcWithTrans = [
      '[12000,2000]晴(12000,500)天(12500,500)',
      '[00:12.00]Sunny Day',
    ].join('\n')
    const lines = parseRichLyrics(qrcWithTrans)
    expect(lines).toHaveLength(1)
    expect(lines[0]?.isWordSynced).toBe(true)
    expect(lines[0]?.text).toBe('晴天')
    expect(lines[0]?.translatedText).toBe('Sunny Day')
  })
})
