import { describe, expect, it } from 'vitest'
import type { AlbumItem } from '../../api/client'
import {
  computeAlbumGridMetrics,
  computeMasonryLayout,
  estimateMasonryCardHeight,
  filterAndSortAlbums,
  parseAlbumWallSort,
  parseAlbumWallViewMode,
  sliceVisibleMasonryItems,
} from './albumWallLayout'

function makeAlbum(overrides: Partial<AlbumItem> & { id: number }): AlbumItem {
  return {
    title: `Album ${overrides.id}`,
    artist: 'Aimer',
    year: 2024,
    song_count: 1,
    cover_song_id: overrides.id,
    latest_added_at: '2026-12-29T00:00:00Z',
    preview_tracks: ['Track 1'],
    ...overrides,
  }
}

describe('albumWallLayout', () => {
  it('parses persisted view mode and sort safely with poster/recent defaults', () => {
    expect(parseAlbumWallViewMode(null)).toBe('poster')
    expect(parseAlbumWallViewMode('unknown')).toBe('poster')
    expect(parseAlbumWallViewMode('grid')).toBe('grid')
    expect(parseAlbumWallViewMode('list')).toBe('list')
    expect(parseAlbumWallViewMode('masonry')).toBe('masonry')

    expect(parseAlbumWallSort(null)).toBe('recent')
    expect(parseAlbumWallSort('bad')).toBe('recent')
    expect(parseAlbumWallSort('count')).toBe('count')
  })

  it('filters by title, artist, or preview track and sorts stably', () => {
    const albums = [
      makeAlbum({
        id: 1,
        title: 'Beta',
        artist: 'Aimer',
        song_count: 3,
        year: 2020,
        latest_added_at: '2026-01-01T00:00:00Z',
        preview_tracks: ['StarRingChild'],
      }),
      makeAlbum({
        id: 2,
        title: 'Alpha',
        artist: 'YOASOBI',
        song_count: 10,
        year: 2023,
        latest_added_at: '2026-06-01T00:00:00Z',
        preview_tracks: ['Idol', 'Monster'],
      }),
    ]

    expect(filterAndSortAlbums(albums, '', 'recent').map((a) => a.id)).toEqual([
      2, 1,
    ])
    expect(filterAndSortAlbums(albums, '', 'title').map((a) => a.id)).toEqual([
      2, 1,
    ])
    expect(filterAndSortAlbums(albums, '', 'count').map((a) => a.id)).toEqual([
      2, 1,
    ])
    expect(
      filterAndSortAlbums(albums, 'starring', 'recent').map((a) => a.id),
    ).toEqual([1])
  })

  it('computes distinct column counts across grid, poster, list, and masonry', () => {
    const grid = computeAlbumGridMetrics(960, 'grid')
    const poster = computeAlbumGridMetrics(960, 'poster')
    const list = computeAlbumGridMetrics(960, 'list')
    const masonry = computeAlbumGridMetrics(960, 'masonry')

    expect(list.columns).toBe(1)
    expect(poster.columns).toBeGreaterThanOrEqual(grid.columns)
    expect(masonry.columns).toBeLessThanOrEqual(grid.columns)
    expect(grid.cardWidth).toBeGreaterThan(120)
  })

  it('produces natural height variation and virtual viewport slicing in masonry layout', () => {
    const single = makeAlbum({
      id: 1,
      song_count: 1,
      preview_tracks: ['Only One'],
    })
    const fullAlbum = makeAlbum({
      id: 2,
      song_count: 12,
      preview_tracks: ['Intro', 'Main', 'Outro'],
    })
    expect(estimateMasonryCardHeight(fullAlbum, 240)).toBeGreaterThan(
      estimateMasonryCardHeight(single, 240),
    )

    const many = Array.from({ length: 120 }, (_, i) =>
      makeAlbum({
        id: i + 1,
        song_count: (i % 5) + 1,
        preview_tracks: Array.from(
          { length: Math.min(3, (i % 5) + 1) },
          (_, t) => `Song ${t + 1}`,
        ),
      }),
    )
    const layout = computeMasonryLayout(many, 1000)
    expect(layout.items).toHaveLength(120)
    expect(layout.totalHeight).toBeGreaterThan(2000)

    const visibleAtTop = sliceVisibleMasonryItems(layout.items, 0, 700, 300)
    expect(visibleAtTop.length).toBeGreaterThan(0)
    expect(visibleAtTop.length).toBeLessThan(35)

    const visibleMid = sliceVisibleMasonryItems(layout.items, 2000, 700, 300)
    expect(visibleMid.length).toBeGreaterThan(0)
    expect(visibleMid.every((item) => item.top + item.height >= 1700)).toBe(
      true,
    )
  })
})
