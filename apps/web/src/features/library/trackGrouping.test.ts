import { beforeEach, describe, expect, it } from 'vitest'
import type { TrackTableRow } from './TrackTable'
import {
  type ArtistItem,
  buildGroupedTrackRows,
  computeArtistGridMetrics,
  filterAndSortArtists,
  loadTrackGroupMode,
  parseArtistWallSort,
  parseArtistWallViewMode,
  parseTrackGroupMode,
  saveTrackGroupMode,
} from './trackGrouping'

const SAMPLE_SONGS: TrackTableRow[] = [
  {
    id: 1,
    title: 'S1',
    artist: 'Aimer',
    album: 'Sun Dance',
    duration_seconds: 100,
  },
  {
    id: 2,
    title: 'S2',
    artist: 'Aimer',
    album: 'daydream',
    duration_seconds: 200,
  },
  {
    id: 3,
    title: 'S3',
    artist: 'Aimer',
    album: 'daydream',
    duration_seconds: 150,
  },
  { id: 4, title: 'S4', artist: null, album: null, duration_seconds: 90 },
  {
    id: 5,
    title: 'S5',
    artist: '米津玄師',
    album: 'STRAY SHEEP',
    duration_seconds: 120,
  },
  { id: 6, title: 'S6', artist: '米津玄師', album: '', duration_seconds: 110 },
]

describe('trackGrouping', () => {
  beforeEach(() => {
    window.localStorage.clear()
  })

  it('parses and persists track group modes safely', () => {
    expect(parseTrackGroupMode('album')).toBe('album')
    expect(parseTrackGroupMode('artist')).toBe('artist')
    expect(parseTrackGroupMode('flat')).toBe('flat')
    expect(parseTrackGroupMode('invalid')).toBe('flat')
    expect(parseTrackGroupMode(null)).toBe('flat')

    expect(loadTrackGroupMode('playlist:demo')).toBe('flat')
    saveTrackGroupMode('playlist:demo', 'album')
    expect(loadTrackGroupMode('playlist:demo')).toBe('album')
    expect(loadTrackGroupMode('playlist:other')).toBe('flat')
  })

  it('returns flat rows unchanged when groupMode is flat', () => {
    const res = buildGroupedTrackRows(SAMPLE_SONGS, 'flat', new Set())
    expect(res.groups).toHaveLength(0)
    expect(res.virtualItems).toHaveLength(SAMPLE_SONGS.length)
    expect(res.virtualItems.every((r) => r.type === 'track')).toBe(true)
    expect(res.orderedSongs.map((s) => s.id)).toEqual([1, 2, 3, 4, 5, 6])
  })

  it('groups by album with count desc, name asc, and unknown album always last', () => {
    const res = buildGroupedTrackRows(SAMPLE_SONGS, 'album', new Set())

    // daydream(2) > STRAY SHEEP(1) & Sun Dance(1) > 未知专辑(2 但始终垫底)
    expect(res.groups.map((g) => g.label)).toEqual([
      'daydream',
      'STRAY SHEEP',
      'Sun Dance',
      '未知专辑',
    ])
    expect(res.groups[0]?.count).toBe(2)
    expect(res.groups[0]?.totalDurationSeconds).toBe(350)
    expect(res.groups[0]?.coverSongId).toBe(2)
    expect(res.groups[3]?.isUnknown).toBe(true)
    expect(res.groups[3]?.count).toBe(2)

    // orderedSongs 按分组展开后的显示顺序排列，且保留组内输入顺序
    expect(res.orderedSongs.map((s) => s.id)).toEqual([2, 3, 5, 1, 4, 6])
    expect(res.virtualItems.filter((r) => r.type === 'header')).toHaveLength(4)
    expect(res.virtualItems.filter((r) => r.type === 'track')).toHaveLength(6)
  })

  it('groups by artist with unknown artist always last and hides collapsed group tracks', () => {
    const full = buildGroupedTrackRows(SAMPLE_SONGS, 'artist', new Set())
    expect(full.groups.map((g) => g.label)).toEqual([
      'Aimer',
      '米津玄師',
      '未知艺人',
    ])
    expect(full.groups[0]?.count).toBe(3)
    expect(full.groups[2]?.isUnknown).toBe(true)

    const aimerKey = full.groups[0]?.key ?? ''
    const collapsed = buildGroupedTrackRows(
      SAMPLE_SONGS,
      'artist',
      new Set([aimerKey]),
    )

    // Aimer 折叠后只保留分组头，其 3 首曲目不出现在 virtualItems 中
    expect(
      collapsed.virtualItems.filter((r) => r.type === 'header'),
    ).toHaveLength(3)
    expect(
      collapsed.virtualItems.filter((r) => r.type === 'track'),
    ).toHaveLength(3)
    // 但 orderedSongs 仍包含完整列表以便连续播放
    expect(collapsed.orderedSongs).toHaveLength(6)

    // 未折叠的 米津玄師 第一首歌的 orderedIndex 仍应准确指向 3（跳过 Aimer 的 3 首）
    const firstVisibleTrack = collapsed.virtualItems.find(
      (r) => r.type === 'track',
    )
    expect(firstVisibleTrack?.type).toBe('track')
    if (firstVisibleTrack?.type === 'track') {
      expect(firstVisibleTrack.song.id).toBe(5)
      expect(firstVisibleTrack.orderedIndex).toBe(3)
      expect(firstVisibleTrack.indexInGroup).toBe(1)
    }
  })

  it('filters and sorts artists across all 4 dimensions and computes grid metrics', () => {
    expect(parseArtistWallViewMode('list')).toBe('list')
    expect(parseArtistWallViewMode('other')).toBe('grid')
    expect(parseArtistWallSort('albums')).toBe('albums')
    expect(parseArtistWallSort('bad')).toBe('songs')

    const artists: ArtistItem[] = [
      {
        id: 1,
        name: 'Beta',
        song_count: 5,
        album_count: 3,
        cover_song_id: 10,
        latest_added_at: '2026-12-20T00:00:00Z',
      },
      {
        id: 2,
        name: 'Alpha',
        song_count: 12,
        album_count: 1,
        cover_song_id: 20,
        latest_added_at: '2026-12-10T00:00:00Z',
      },
      {
        id: 3,
        name: 'Gamma',
        song_count: 8,
        album_count: 2,
        cover_song_id: 30,
        latest_added_at: '2026-12-30T00:00:00Z',
      },
    ]

    expect(
      filterAndSortArtists(artists, '', 'songs').map((a) => a.name),
    ).toEqual(['Alpha', 'Gamma', 'Beta'])
    expect(
      filterAndSortArtists(artists, '', 'albums').map((a) => a.name),
    ).toEqual(['Beta', 'Gamma', 'Alpha'])
    expect(
      filterAndSortArtists(artists, '', 'recent').map((a) => a.name),
    ).toEqual(['Gamma', 'Beta', 'Alpha'])
    expect(
      filterAndSortArtists(artists, '', 'name').map((a) => a.name),
    ).toEqual(['Alpha', 'Beta', 'Gamma'])
    expect(
      filterAndSortArtists(artists, 'gam', 'songs').map((a) => a.name),
    ).toEqual(['Gamma'])

    const listMetrics = computeArtistGridMetrics(960, 'list')
    expect(listMetrics.columns).toBe(1)
    expect(listMetrics.rowHeight).toBeGreaterThan(50)

    const gridMetrics = computeArtistGridMetrics(960, 'grid')
    expect(gridMetrics.columns).toBeGreaterThanOrEqual(4)
    expect(gridMetrics.rowHeight).toBeGreaterThan(180)
  })
})
