import { describe, expect, it } from 'vitest'
import {
  analyzeDuplicateGroupContext,
  buildDuplicatesCsv,
  buildDuplicatesJson,
  computeCoveragePercent,
  type DuplicatesReport,
  filterDuplicateGroups,
  formatAudioSpecBadge,
  formatFileSize,
  getDuplicateMatchMeta,
} from './duplicatesUtils'

const SAMPLE_REPORT: DuplicatesReport = {
  total_groups: 1,
  total_duplicate_tracks: 2,
  exact_hash_groups: 0,
  acoustid_groups: 0,
  acoustic_groups: 1,
  dismissed_pairs_count: 0,
  min_similarity: 0.85,
  groups: [
    {
      group_id: '1-2',
      match_kind: 'acoustic',
      similarity: 0.9625,
      dismissed: false,
      recommended_keep_song_id: 1,
      tracks: [
        {
          song_id: 1,
          title: 'Kataomoi, "Live"',
          artist: 'Aimer',
          album: 'daydream',
          path: '/music/Aimer/Kataomoi.flac',
          relative_path: 'Aimer/Kataomoi.flac',
          root_id: 1,
          root_name: '主曲库',
          read_only: true,
          format: 'flac',
          bitrate: 940,
          sample_rate: 44100,
          bit_depth: 16,
          channels: 2,
          duration_seconds: 210,
          file_size: 31_457_280,
          has_embedded_artwork: true,
          has_lyrics: true,
          is_favorite: true,
          rating: 10,
          play_count: 12,
          quality_score: 1450,
          recommended_keep: true,
          keep_reason: 'FLAC 无损 · 940 kbps',
          acoustid_id: null,
          fingerprint_source: 'computed',
        },
        {
          song_id: 2,
          title: 'Kataomoi',
          artist: 'Aimer',
          album: 'daydream',
          path: '/music/mp3/Kataomoi.mp3',
          relative_path: 'mp3/Kataomoi.mp3',
          root_id: 1,
          root_name: '主曲库',
          read_only: true,
          format: 'mp3',
          bitrate: 320,
          sample_rate: 44100,
          bit_depth: null,
          channels: 2,
          duration_seconds: 210,
          file_size: 8_388_608,
          has_embedded_artwork: false,
          has_lyrics: false,
          is_favorite: false,
          rating: 0,
          play_count: 0,
          quality_score: 520,
          recommended_keep: false,
          keep_reason: 'MP3 · 320 kbps',
          acoustid_id: null,
          fingerprint_source: 'computed',
        },
      ],
    },
  ],
}

describe('duplicatesUtils', () => {
  it('formats file sizes and fingerprint coverage percentages accurately', () => {
    expect(formatFileSize(0)).toBe('0 B')
    expect(formatFileSize(512)).toBe('512 B')
    expect(formatFileSize(1024 * 1024 * 30)).toBe('30.0 MB')
    expect(formatFileSize(1024 * 1024 * 1024 * 1.5)).toBe('1.5 GB')

    expect(computeCoveragePercent(null)).toBe(0)
    expect(
      computeCoveragePercent({ total_songs: 0, fingerprinted_songs: 0 }),
    ).toBe(0)
    expect(
      computeCoveragePercent({ total_songs: 200, fingerprinted_songs: 150 }),
    ).toBe(75)
  })

  it('builds readable audio spec badges and match metadata', () => {
    const flac = SAMPLE_REPORT.groups[0]?.tracks[0]
    const mp3 = SAMPLE_REPORT.groups[0]?.tracks[1]
    expect(flac).toBeDefined()
    expect(mp3).toBeDefined()

    if (flac && mp3) {
      expect(formatAudioSpecBadge(flac)).toBe(
        'FLAC · 940 kbps · 44.1kHz/16bit · 30.0 MB',
      )
      expect(formatAudioSpecBadge(mp3)).toBe(
        'MP3 · 320 kbps · 44.1kHz · 8.0 MB',
      )
    }

    expect(getDuplicateMatchMeta('exact_hash', 1)).toEqual({
      label: '完全一致',
      tone: 'exact',
    })
    expect(getDuplicateMatchMeta('acoustid', 1)).toEqual({
      label: '同 AcoustID',
      tone: 'acoustid',
    })
    expect(getDuplicateMatchMeta('acoustic', 0.9625)).toEqual({
      label: '跨格式同曲 · 96%',
      tone: 'acoustic',
    })
  })

  it('exports escaped UTF-8 BOM CSV and formatted JSON reports', () => {
    const csv = buildDuplicatesCsv(SAMPLE_REPORT)
    expect(csv.startsWith('\uFEFFgroup_id,match_kind,')).toBe(true)
    // 包含逗号与双引号的标题应正确按 RFC 4180 转义
    expect(csv).toContain('"Kataomoi, ""Live"""')
    expect(csv.split('\n')).toHaveLength(3)

    const json = buildDuplicatesJson(SAMPLE_REPORT)
    const parsed = JSON.parse(json) as DuplicatesReport
    expect(parsed.total_groups).toBe(1)
    expect(parsed.groups[0]?.recommended_keep_song_id).toBe(1)
  })

  it('filters duplicate groups by title, artist, album, or path', () => {
    expect(filterDuplicateGroups(SAMPLE_REPORT.groups, '')).toHaveLength(1)
    expect(filterDuplicateGroups(SAMPLE_REPORT.groups, 'aimer')).toHaveLength(1)
    expect(
      filterDuplicateGroups(SAMPLE_REPORT.groups, 'mp3/kataomoi'),
    ).toHaveLength(1)
    expect(
      filterDuplicateGroups(SAMPLE_REPORT.groups, 'daydream'),
    ).toHaveLength(1)
    expect(
      filterDuplicateGroups(SAMPLE_REPORT.groups, 'nonexistent'),
    ).toHaveLength(0)

    // 检测跨专辑与不同艺人语境，并验证过滤开关
    const baseGroup = SAMPLE_REPORT.groups[0]
    expect(baseGroup).toBeDefined()
    if (baseGroup) {
      const sameCtx = analyzeDuplicateGroupContext(baseGroup)
      expect(sameCtx.isCrossAlbum).toBe(false)
      expect(sameCtx.isDifferentArtist).toBe(false)

      const crossGroup = {
        ...baseGroup,
        group_id: '1-2-cross',
        tracks: [
          baseGroup.tracks[0],
          {
            ...baseGroup.tracks[1],
            album: 'Best Selection',
            artist: 'Cover Singer',
          },
        ],
      }
      const crossCtx = analyzeDuplicateGroupContext(crossGroup)
      expect(crossCtx.isCrossAlbum).toBe(true)
      expect(crossCtx.isDifferentArtist).toBe(true)
      expect(
        filterDuplicateGroups([baseGroup, crossGroup], '', {
          hideCrossAlbum: true,
        }),
      ).toHaveLength(1)
      expect(
        filterDuplicateGroups([baseGroup, crossGroup], '', {
          hideDifferentArtist: true,
        }),
      ).toHaveLength(1)
      expect(
        filterDuplicateGroups([baseGroup, crossGroup], '', {
          matchKind: 'exact_hash',
        }),
      ).toHaveLength(0)
    }
  })
})
