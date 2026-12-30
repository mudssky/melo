import { describe, expect, it } from 'vitest'
import type { UnifiedPlaylistCard } from './AlbumsAndPlaylistsView'
import {
  computePlaylistGridMetrics,
  filterAndSortPlaylists,
  formatPlaylistUpdatedDate,
  formatTotalDuration,
  parsePlaylistWallSort,
  parsePlaylistWallSortOrder,
  parsePlaylistWallViewMode,
} from './playlistWallLayout'

function makeCard(
  overrides: Partial<UnifiedPlaylistCard> & { key: string; name: string },
): UnifiedPlaylistCard {
  return {
    count: 10,
    totalDurationSeconds: 1800,
    updatedAt: '2026-12-29T10:00:00Z',
    customCoverUrl: null,
    coverSongIds: [1, 2, 3, 4],
    subtitle: '自建歌单',
    kind: 'static',
    target: { type: 'stored', name: overrides.name },
    ...overrides,
  }
}

describe('playlistWallLayout', () => {
  it('parses persisted view mode and sort preferences with safe defaults', () => {
    expect(parsePlaylistWallViewMode(null)).toBe('grid')
    expect(parsePlaylistWallViewMode('list')).toBe('list')
    expect(parsePlaylistWallViewMode('invalid')).toBe('grid')

    expect(parsePlaylistWallSort(null)).toBe('recent')
    expect(parsePlaylistWallSort('count')).toBe('count')
    expect(parsePlaylistWallSort('name')).toBe('name')
    expect(parsePlaylistWallSort('bogus')).toBe('recent')

    expect(parsePlaylistWallSortOrder(null, 'name')).toBe('asc')
    expect(parsePlaylistWallSortOrder(null, 'recent')).toBe('desc')
    expect(parsePlaylistWallSortOrder('asc', 'count')).toBe('asc')
  })

  it('filters by type/keyword and sorts by recent, count, and name', () => {
    const cards: UnifiedPlaylistCard[] = [
      makeCard({
        key: 'a',
        name: '深夜听歌',
        kind: 'static',
        count: 12,
        updatedAt: '2026-12-28T08:00:00Z',
      }),
      makeCard({
        key: 'b',
        name: 'ACG',
        kind: 'folder',
        subtitle: '目录 · ACG/OST',
        count: 85,
        updatedAt: '2026-12-30T09:00:00Z',
      }),
      makeCard({
        key: 'c',
        name: '空时间歌单',
        kind: 'smart',
        count: 3,
        updatedAt: null,
      }),
    ]

    // 默认按最近更新倒序，空时间始终沉底
    expect(
      filterAndSortPlaylists(cards, 'all', '', 'recent', 'desc').map(
        (c) => c.key,
      ),
    ).toEqual(['b', 'a', 'c'])

    // 按最近更新升序时，空时间仍沉底而非排第一
    expect(
      filterAndSortPlaylists(cards, 'all', '', 'recent', 'asc').map(
        (c) => c.key,
      ),
    ).toEqual(['a', 'b', 'c'])

    // 按曲目最多
    expect(
      filterAndSortPlaylists(cards, 'all', '', 'count', 'desc').map(
        (c) => c.key,
      ),
    ).toEqual(['b', 'a', 'c'])

    // 按类型与关键词过滤
    expect(
      filterAndSortPlaylists(cards, 'folder', 'ost', 'name', 'asc').map(
        (c) => c.key,
      ),
    ).toEqual(['b'])
    expect(
      filterAndSortPlaylists(cards, 'custom', '', 'name', 'asc').map(
        (c) => c.key,
      ),
    ).toEqual(['c', 'a'])
  })

  it('computes grid metrics and formats duration/date cleanly', () => {
    const grid = computePlaylistGridMetrics(1000, 'grid')
    expect(grid.columns).toBeGreaterThanOrEqual(4)
    expect(grid.rowHeight).toBeGreaterThan(grid.cardWidth)

    const list = computePlaylistGridMetrics(1000, 'list')
    expect(list.columns).toBe(1)
    expect(list.rowHeight).toBe(64)

    expect(formatTotalDuration(0)).toBe('0 分钟')
    expect(formatTotalDuration(45)).toBe('45 秒')
    expect(formatTotalDuration(200)).toBe('3 分 20 秒')
    expect(formatTotalDuration(2520)).toBe('42 分钟')
    expect(formatTotalDuration(4680)).toBe('1 小时 18 分')

    expect(formatPlaylistUpdatedDate('2026-12-30T11:22:33Z')).toBe('2026-12-30')
    expect(formatPlaylistUpdatedDate(null)).toBe('—')
  })
})
