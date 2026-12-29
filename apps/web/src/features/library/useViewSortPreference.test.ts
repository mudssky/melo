import { describe, expect, it } from 'vitest'
import {
  defaultOrderForSort,
  formatTrackDate,
  type SortableTrackLike,
  sortTrackItems,
} from './useViewSortPreference'

const SAMPLE_TRACKS: SortableTrackLike[] = [
  {
    id: 1,
    title: 'Zeta',
    artist: 'HITA',
    duration_seconds: 260,
    is_favorite: false,
    rating: 8,
    added_at: '2022-05-10T08:00:00Z',
    file_mtime: 1652169600,
    relative_path: 'VocaloidCN/Zeta.flac',
  },
  {
    id: 2,
    title: 'Alpha',
    artist: null,
    duration_seconds: 180,
    is_favorite: true,
    rating: 8,
    added_at: '2025-11-20T10:30:00Z',
    file_mtime: 1763634600,
    relative_path: 'ACG/Alpha.mp3',
  },
  {
    id: 3,
    title: 'Beta',
    artist: 'Aimer',
    duration_seconds: null,
    is_favorite: false,
    rating: 10,
    added_at: '2024-01-15T12:00:00Z',
    file_mtime: 1705320000,
    relative_path: 'Pop/Beta.flac',
  },
]

describe('useViewSortPreference 纯排序与时间格式化逻辑', () => {
  it('按加入时间倒序将最新曲目排在最前', () => {
    const sorted = sortTrackItems(SAMPLE_TRACKS, 'added_at', 'desc')
    expect(sorted.map((t) => t.id)).toEqual([2, 3, 1])
  })

  it('按评分倒序时同分优先红心喜欢', () => {
    const sorted = sortTrackItems(SAMPLE_TRACKS, 'rating', 'desc')
    expect(sorted.map((t) => t.id)).toEqual([3, 2, 1])
  })

  it('按艺人或时长排序时缺失值始终排在末尾', () => {
    const byArtist = sortTrackItems(SAMPLE_TRACKS, 'artist', 'asc')
    expect(byArtist.map((t) => t.id)).toEqual([3, 1, 2])

    const byDuration = sortTrackItems(SAMPLE_TRACKS, 'duration', 'asc')
    expect(byDuration.map((t) => t.id)).toEqual([2, 1, 3])
  })

  it('时间与评分默认倒序，标题默认升序，并正确格式化日期', () => {
    expect(defaultOrderForSort('added_at')).toBe('desc')
    expect(defaultOrderForSort('file_mtime')).toBe('desc')
    expect(defaultOrderForSort('rating')).toBe('desc')
    expect(defaultOrderForSort('title')).toBe('asc')

    const d = formatTrackDate('2025-11-20T10:30:00Z', 1763634600, 'added_at')
    expect(d.short).toMatch(/^\d{4}-\d{2}-\d{2}$/)
    expect(formatTrackDate('', 0, 'added_at').short).toBe('—')
  })
})
