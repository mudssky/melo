import {
  type LyricLine,
  parseLrcLike,
  parseQrc,
  parseTTML,
  parseYrc,
} from '@applemusic-like-lyrics/lyric'

export interface TimedLyricLine {
  timestampSeconds: number
  text: string
}

/** 单个逐字/逐词歌词时间切片（时间单位统一为秒）。 */
export interface RichLyricWord {
  word: string
  startTime: number
  endTime: number
}

/** 完整富歌词行（同时兼容真实逐字格式与普通 LRC 平滑估算，并支持双语翻译副行）。 */
export interface RichLyricLine extends TimedLyricLine {
  startTime: number
  endTime: number
  words: RichLyricWord[]
  /** 是否来自原始逐字时间戳（ELRC / QRC / YRC / TTML），`false` 表示由行级 LRC 按语速平滑估算。 */
  isWordSynced: boolean
  /** 同时间戳合并出的翻译/副行文本。 */
  translatedText?: string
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
  const pos = Math.max(0, positionSeconds) + 0.14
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
 * 将纯文本或原始 LRC 文本归一化为行级时间轴数组。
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

/** 将一句普通文本切分为逐字/逐词单元（CJK 单字，拉丁词附带尾随空格）。 */
function tokenizeLineForSweep(text: string): string[] {
  const tokens: string[] = []
  const matcher =
    /[A-Za-z0-9']+[\u2019']?[A-Za-z0-9']*\s*|[\p{Script=Han}\p{Script=Hiragana}\p{Script=Katakana}\p{Script=Hangul}]\s*|\S\s*/gu
  let match = matcher.exec(text)
  while (match !== null) {
    tokens.push(match[0])
    match = matcher.exec(text)
  }
  return tokens.length > 0 ? tokens : [text]
}

/** 计算单个词元的相对演唱时长权重（标点短促、汉字均衡、长英文词按音节估算）。 */
function tokenDurationWeight(token: string): number {
  const trimmed = token.trim()
  if (!trimmed) return 0.2
  if (/^[\p{P}\p{S}]+$/u.test(trimmed)) return 0.32
  if (/^[A-Za-z0-9'’]+$/.test(trimmed)) {
    return Math.max(0.75, Math.min(2.6, trimmed.length * 0.28))
  }
  return 1
}

/** 为仅有行级时间戳的普通 LRC 按人声语速平滑估算逐字区间，并防止漫长间奏拖慢扫字速度。 */
function buildEstimatedWords(
  text: string,
  startTime: number,
  nextStartTime: number,
): RichLyricWord[] {
  const tokens = tokenizeLineForSweep(text)
  const weights = tokens.map(tokenDurationWeight)
  const totalWeight = weights.reduce((sum, w) => sum + w, 0) || 1
  const rawSpan = Math.max(0.6, nextStartTime - startTime)
  // 钳制单行有效演唱时长：避免 20 秒大间奏前那一句被拉成慢动作
  const naturalCap = Math.max(2.6, totalWeight * 0.42)
  const effectiveSpan = Math.min(rawSpan * 0.92, naturalCap)

  let cursor = startTime
  return tokens.map((word, idx) => {
    const portion = ((weights[idx] ?? 1) / totalWeight) * effectiveSpan
    const nextCursor = cursor + portion
    const item: RichLyricWord = {
      word,
      startTime: cursor,
      endTime: Math.max(cursor + 0.05, nextCursor),
    }
    cursor = nextCursor
    return item
  })
}

const LRC_TRANSLATION_LINE_PATTERN = /^\[(\d+):(\d+(?:\.\d+)?)\]\s*(.*)$/

/** 提取混排在逐字歌词（YRC / QRC / KRC）中的标准 `[mm:ss.xx]` LRC 行，供后续同时间戳双语合并。 */
function extractAppendedLrcLines(raw: string): LyricLine[] {
  const lines: LyricLine[] = []
  for (const rawLine of raw.split(/\r?\n/)) {
    const trimmed = rawLine.trim()
    if (!trimmed) continue
    const lrcMatch = trimmed.match(LRC_TRANSLATION_LINE_PATTERN)
    if (!lrcMatch?.[1] || !lrcMatch[2]) continue
    const mins = Number(lrcMatch[1])
    const secs = Number(lrcMatch[2])
    const text = (lrcMatch[3] ?? '').trim()
    if (!text) continue
    const startTime = Math.round((mins * 60 + secs) * 1000)
    lines.push({
      words: [
        { word: text, startTime, endTime: startTime + 1000, romanWord: '' },
      ],
      translatedLyric: '',
      romanLyric: '',
      startTime,
      endTime: startTime + 1000,
      isBG: false,
      isDuet: false,
    })
  }
  return lines
}

/** 解析 KRC / 汽水音乐逐字格式（`[lineStartMs,lineDurMs]<wordOffsetMs,wordDurMs,0>词`），并兼容混排的 `[mm:ss.xx]` 译文行。 */
function parseKrcLike(raw: string): LyricLine[] {
  const lines: LyricLine[] = []
  const krcLinePattern = /^\[(\d+),(\d+)\](.+)$/
  const krcWordPattern = /<(\d+),(\d+)(?:,\d+)?>([^<]*)/g

  for (const rawLine of raw.split(/\r?\n/)) {
    const trimmed = rawLine.trim()
    if (!trimmed) continue

    const krcMatch = trimmed.match(krcLinePattern)
    if (krcMatch?.[1] && krcMatch[2] && krcMatch[3]?.includes('<')) {
      const lineStart = Number(krcMatch[1])
      const lineDur = Number(krcMatch[2])
      const body = krcMatch[3]
      const words: LyricLine['words'] = []
      krcWordPattern.lastIndex = 0
      let wordMatch = krcWordPattern.exec(body)
      while (wordMatch !== null) {
        const offset = Number(wordMatch[1])
        const dur = Number(wordMatch[2])
        const word = wordMatch[3] ?? ''
        if (word.length > 0) {
          const startTime = lineStart + offset
          words.push({
            word,
            startTime,
            endTime: startTime + Math.max(40, dur),
            romanWord: '',
          })
        }
        wordMatch = krcWordPattern.exec(body)
      }
      if (words.length > 0) {
        const lastEnd = words[words.length - 1]?.endTime ?? lineStart + lineDur
        lines.push({
          words,
          translatedLyric: '',
          romanLyric: '',
          startTime: lineStart,
          endTime: Math.max(lineStart + lineDur, lastEnd),
          isBG: false,
          isDuet: false,
        })
      }
      continue
    }

    // 兼容同文本中附带的 [mm:ss.xx] 译文行，交由后续同时间戳合并器自动配对
    const lrcMatch = trimmed.match(LRC_TRANSLATION_LINE_PATTERN)
    if (lrcMatch?.[1] && lrcMatch[2]) {
      const mins = Number(lrcMatch[1])
      const secs = Number(lrcMatch[2])
      const text = (lrcMatch[3] ?? '').trim()
      if (text) {
        const startTime = Math.round((mins * 60 + secs) * 1000)
        lines.push({
          words: [
            { word: text, startTime, endTime: startTime + 1000, romanWord: '' },
          ],
          translatedLyric: '',
          romanLyric: '',
          startTime,
          endTime: startTime + 1000,
          isBG: false,
          isDuet: false,
        })
      }
    }
  }
  return lines
}

/** 使用 `@applemusic-like-lyrics/lyric` 自动识别并解析 TTML / YRC / QRC / KRC / Enhanced LRC / 普通 LRC。 */
function parseWithAmll(raw: string): LyricLine[] {
  const trimmed = raw.trim()
  if (!trimmed) return []
  try {
    if (trimmed.includes('<tt') || trimmed.includes('<p begin=')) {
      const ttml = parseTTML(trimmed)
      if (ttml.lines.length > 0) return ttml.lines
    }
    if (/^\[\d+,\d+\]<\d+,\d+/m.test(trimmed)) {
      const krc = parseKrcLike(trimmed)
      if (krc.length > 0) return krc
    }
    if (/^\[\d+,\d+\]\(\d+,\d+/m.test(trimmed)) {
      const yrc = parseYrc(trimmed)
      if (yrc.length > 0) {
        const appendedLrc = extractAppendedLrcLines(trimmed)
        return appendedLrc.length > 0 ? [...yrc, ...appendedLrc] : yrc
      }
    }
    if (/\[\d+,\d+\][^[\n]*\(\d+,\d+\)/m.test(trimmed)) {
      const qrc = parseQrc(trimmed)
      if (qrc.length > 0) {
        const appendedLrc = extractAppendedLrcLines(trimmed)
        return appendedLrc.length > 0 ? [...qrc, ...appendedLrc] : qrc
      }
    }
    const lrcRes = parseLrcLike(trimmed, { mode: 'spl' })
    if (lrcRes.lines.length > 0) return lrcRes.lines
  } catch {
    // 非规范格式静默回退到宽松行级解析
  }
  return []
}

/**
 * 解析富歌词时间轴（支持逐字格式 TTML / YRC / QRC / Enhanced LRC / SPL，自动合并双语翻译行，并为普通 LRC 估算流畅逐字扫色区间）。
 *
 * # 参数
 * - `raw`：原始歌词文本（优先解析，完整保留逐字标签）
 * - `fallbackTimed`：后端已解析的行级时间轴兜底
 * - `totalDurationSeconds`：歌曲总时长（秒），用于计算末行时长
 *
 * # 返回值
 * - `RichLyricLine[]`：按时间升序排列的富歌词行数组
 */
export function parseRichLyrics(
  raw: string | null | undefined,
  fallbackTimed?: readonly TimedLyricLine[] | null,
  totalDurationSeconds?: number | null,
): RichLyricLine[] {
  const amllLines = raw ? parseWithAmll(raw) : []

  if (amllLines.length > 0) {
    const filtered = amllLines
      .map((line) => {
        const text = line.words
          .map((w) => w.word)
          .join('')
          .trim()
        return { line, text }
      })
      .filter((entry) => entry.text.length > 0)
      .sort(
        (a, b) =>
          a.line.startTime - b.line.startTime ||
          b.line.words.length - a.line.words.length,
      )

    // 合并同时间戳的双语翻译行（例如原词与中文翻译共享 [00:12.30]）
    const merged: { line: LyricLine; text: string; translatedText?: string }[] =
      []
    for (const entry of filtered) {
      const prev = merged[merged.length - 1]
      if (
        prev &&
        Math.abs(entry.line.startTime - prev.line.startTime) <= 35 &&
        !prev.translatedText &&
        entry.text !== prev.text
      ) {
        if (prev.line.words.length <= 1 && entry.line.words.length > 1) {
          prev.translatedText = prev.text
          prev.line = entry.line
          prev.text = entry.text
        } else {
          prev.translatedText = entry.text
        }
      } else {
        merged.push({
          line: entry.line,
          text: entry.text,
          translatedText: entry.line.translatedLyric?.trim() || undefined,
        })
      }
    }

    return merged.map((entry, idx) => {
      const startTime = Math.max(0, entry.line.startTime / 1000)
      const nextEntry = merged[idx + 1]
      const fallbackEnd =
        nextEntry != null
          ? Math.max(startTime + 0.6, nextEntry.line.startTime / 1000)
          : totalDurationSeconds && totalDurationSeconds > startTime
            ? Math.min(totalDurationSeconds, startTime + 6)
            : startTime + 4.5
      const rawEnd =
        entry.line.endTime > entry.line.startTime
          ? entry.line.endTime / 1000
          : fallbackEnd

      const validWords = entry.line.words
        .filter((w) => w.word.length > 0)
        .map((w) => ({
          word: w.word,
          startTime: Math.max(0, w.startTime / 1000),
          endTime: Math.max(
            w.startTime / 1000 + 0.04,
            (w.endTime > w.startTime ? w.endTime : w.startTime + 200) / 1000,
          ),
        }))

      const isWordSynced =
        validWords.length > 1 &&
        validWords.some((w, wIdx) => {
          const prevW = validWords[wIdx - 1]
          return prevW != null && w.startTime > prevW.startTime
        })

      const words = isWordSynced
        ? validWords
        : buildEstimatedWords(entry.text, startTime, fallbackEnd)

      const lastWordEnd = words[words.length - 1]?.endTime ?? fallbackEnd
      return {
        timestampSeconds: startTime,
        startTime,
        endTime: isWordSynced ? Math.max(rawEnd, lastWordEnd) : lastWordEnd,
        text: entry.text,
        words,
        isWordSynced,
        translatedText: entry.translatedText,
      }
    })
  }

  const baseLines =
    fallbackTimed && fallbackTimed.length > 0
      ? [...fallbackTimed].sort(
          (a, b) => a.timestampSeconds - b.timestampSeconds,
        )
      : parseRawLrc(raw)

  return baseLines.map((line, idx) => {
    const startTime = Math.max(0, line.timestampSeconds)
    const nextLine = baseLines[idx + 1]
    const nextStart =
      nextLine != null
        ? Math.max(startTime + 0.6, nextLine.timestampSeconds)
        : totalDurationSeconds && totalDurationSeconds > startTime
          ? Math.min(totalDurationSeconds, startTime + 6)
          : startTime + 4.5
    const words = buildEstimatedWords(line.text, startTime, nextStart)
    return {
      timestampSeconds: startTime,
      startTime,
      endTime: words[words.length - 1]?.endTime ?? nextStart,
      text: line.text,
      words,
      isWordSynced: false,
    }
  })
}

/**
 * 计算单个字/词在当前播放时刻的覆盖进度（`0..=1`）。
 *
 * # 参数
 * - `word`：逐字切片
 * - `timeSeconds`：当前 60fps 播放秒数
 *
 * # 返回值
 * - `number`：`0` 未唱到，`0..1` 正在柔和扫过，`1` 已唱完
 */
export function computeWordProgress(
  word: RichLyricWord,
  timeSeconds: number,
): number {
  if (timeSeconds <= word.startTime) return 0
  if (timeSeconds >= word.endTime) return 1
  const span = Math.max(0.02, word.endTime - word.startTime)
  return Math.max(0, Math.min(1, (timeSeconds - word.startTime) / span))
}
