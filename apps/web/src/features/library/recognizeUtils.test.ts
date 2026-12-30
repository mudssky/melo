import { describe, expect, it } from 'vitest'
import {
  buildEffectiveSearchQuery,
  computeLandmarkCoveragePercent,
  formatRecognizeIndexBytes,
  isHighConfidenceRecognizeMatch,
  splitHighlightedSnippet,
} from './recognizeUtils'

describe('recognizeUtils', () => {
  it('wraps plain terms with lyrics: while preserving structured SmartQuery tokens', () => {
    expect(buildEffectiveSearchQuery('刮风这天', false)).toBe('刮风这天')
    expect(buildEffectiveSearchQuery('刮风这天', true)).toBe('lyrics:刮风这天')
    expect(
      buildEffectiveSearchQuery('artist:周杰伦 "故事的小黄花"', true),
    ).toBe('artist:周杰伦 lyrics:故事的小黄花')
    expect(
      buildEffectiveSearchQuery('artist:周杰伦 "hello world" bpm>=100', true),
    ).toBe('artist:周杰伦 lyrics:"hello world" bpm>=100')
    expect(buildEffectiveSearchQuery('lyrics:晴天', true)).toBe('lyrics:晴天')
  })

  it('splits highlighted lyric snippet case-insensitively', () => {
    const segs = splitHighlightedSnippet(
      'From the Yellow Flower to You',
      'yellow',
    )
    expect(segs).toEqual([
      { offset: 0, text: 'From the ', highlight: false },
      { offset: 9, text: 'Yellow', highlight: true },
      { offset: 15, text: ' Flower to You', highlight: false },
    ])
  })

  it('evaluates early stop threshold and formats bytes', () => {
    expect(
      isHighConfidenceRecognizeMatch([
        {
          song_id: 1,
          title: 'Song',
          artist: null,
          duration_seconds: 200,
          offset_seconds: 42.5,
          confidence: 0.52,
          aligned_votes: 20,
          query_landmarks: 120,
          is_favorite: false,
          rating: 0,
          lyrics_source_kind: 'embedded',
        },
      ]),
    ).toBe(true)

    expect(formatRecognizeIndexBytes(0)).toBe('0 B')
    expect(formatRecognizeIndexBytes(5120)).toBe('5.0 KB')
    expect(formatRecognizeIndexBytes(25 * 1024 * 1024)).toBe('25.0 MB')
    expect(
      computeLandmarkCoveragePercent({
        total_songs: 200,
        indexed_songs: 150,
        missing_songs: 50,
        stale_songs: 0,
        total_landmarks: 500_000,
        index_bytes: 3_000_000,
      }),
    ).toBe(75)
  })
})
