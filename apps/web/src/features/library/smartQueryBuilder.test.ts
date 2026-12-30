import { describe, expect, it } from 'vitest'
import {
  buildSmartQueryDsl,
  describeBpmFeel,
  groupTagsByHierarchy,
  parseSmartQueryToBuilderState,
  type TagSummary,
} from './smartQueryBuilder'

describe('smartQueryBuilder', () => {
  it('compiles visual builder state into SmartQuery DSL and parses it back cleanly', () => {
    const dsl = buildSmartQueryDsl({
      tagStates: {
        '语言/日语': 'include',
        '形式/伴奏': 'exclude',
      },
      rules: [
        {
          id: 1,
          type: 'bpm',
          preset: 'fast',
          min: 156,
          max: 300,
          customRange: false,
        },
        { id: 2, type: 'rating', minStars: 4 },
        { id: 3, type: 'field', fieldKey: 'vtubername', value: 'AZKi' },
        { id: 4, type: 'grouping', value: 'Vtuber/AZKi' },
      ],
      freeText: '',
    })

    expect(dsl).toBe(
      'tag:语言/日语 -tag:形式/伴奏 bpm>=156 rating>=4 field.vtubername:AZKi grouping:Vtuber/AZKi',
    )

    const parsed = parseSmartQueryToBuilderState(dsl)
    expect(parsed.tagStates).toEqual({
      '语言/日语': 'include',
      '形式/伴奏': 'exclude',
    })
    expect(parsed.rules).toHaveLength(4)
    expect(parsed.rules[0]).toMatchObject({
      type: 'bpm',
      preset: 'fast',
      min: 156,
      max: 300,
      customRange: false,
    })
    expect(parsed.rules[2]).toMatchObject({
      type: 'field',
      fieldKey: 'vtubername',
      value: 'AZKi',
    })
  })

  it('groups hierarchical tags by slash prefix and puts flat tags at the end', () => {
    const tags: TagSummary[] = [
      {
        id: 1,
        name: 'Vtuber/AZKi',
        normalized_name: 'vtuber/azki',
        color: null,
        description: null,
        song_count: 64,
        updated_at: '2026-12-30T00:00:00Z',
      },
      {
        id: 2,
        name: 'Vtuber/星街すいせい',
        normalized_name: 'vtuber/星街すいせい',
        color: null,
        description: null,
        song_count: 52,
        updated_at: '2026-12-30T00:00:00Z',
      },
      {
        id: 3,
        name: '纯音乐',
        normalized_name: '纯音乐',
        color: null,
        description: null,
        song_count: 176,
        updated_at: '2026-12-30T00:00:00Z',
      },
      {
        id: 4,
        name: '语言/日语',
        normalized_name: '语言/日语',
        color: null,
        description: null,
        song_count: 500,
        updated_at: '2026-12-30T00:00:00Z',
      },
    ]

    const groups = groupTagsByHierarchy(tags)
    expect(groups.map((g) => g.groupName)).toEqual([
      '语言',
      'Vtuber',
      '常规标签',
    ])
    expect(groups[1]?.tags.map((t) => t.name)).toEqual([
      'Vtuber/AZKi',
      'Vtuber/星街すいせい',
    ])
  })

  it('describes BPM feel labels intuitively', () => {
    expect(describeBpmFeel(null)).toBe('--')
    expect(describeBpmFeel(82)).toBe('慢歌 (82)')
    expect(describeBpmFeel(115)).toBe('中速 (115)')
    expect(describeBpmFeel(140)).toBe('轻快 (140)')
    expect(describeBpmFeel(185)).toBe('高燃 (185)')
  })
})
