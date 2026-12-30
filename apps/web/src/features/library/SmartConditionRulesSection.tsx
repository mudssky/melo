import { Plus, X } from 'lucide-react'
import { type RefObject, useMemo } from 'react'
import {
  buildConditionCatalog,
  type ConditionCatalogEntry,
  filterConditionCatalogGroups,
  RULE_TYPE_LABELS,
} from './smartPlaylistCatalog'
import {
  BPM_FEEL_PRESETS,
  type BuilderRule,
  type CustomFieldKeySummary,
} from './smartQueryBuilder'

interface SmartConditionRulesSectionProps {
  rules: BuilderRule[]
  customFieldKeys: CustomFieldKeySummary[]
  condMenuOpen: boolean
  onToggleCondMenu: () => void
  condSearch: string
  onCondSearchChange: (value: string) => void
  condMenuRef: RefObject<HTMLDivElement | null>
  onAddCondition: (entry: ConditionCatalogEntry) => void
  onUpdateRule: (id: number, updater: (r: BuilderRule) => BuilderRule) => void
  onRemoveRule: (id: number) => void
}

/**
 * 智能拉歌单构造器左栏第 2 区：BPM 体感与扩展属性规则卡片编辑器及分组可搜索式添加菜单。
 */
export function SmartConditionRulesSection({
  rules,
  customFieldKeys,
  condMenuOpen,
  onToggleCondMenu,
  condSearch,
  onCondSearchChange,
  condMenuRef,
  onAddCondition,
  onUpdateRule,
  onRemoveRule,
}: SmartConditionRulesSectionProps) {
  const conditionCatalog = useMemo<ConditionCatalogEntry[]>(
    () => buildConditionCatalog(customFieldKeys),
    [customFieldKeys],
  )

  const filteredConditionGroups = useMemo(
    () => filterConditionCatalogGroups(conditionCatalog, condSearch),
    [conditionCatalog, condSearch],
  )

  return (
    /* 2. 节奏与扩展属性条件 */
    <div
      className="space-y-2.5 rounded-xl border p-3.5"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex items-center justify-between gap-2">
        <div className="text-xs font-semibold">
          2. 节奏体感与扩展属性条件
          <span
            className="ml-1.5 font-normal text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            全部标准列与自定义字段均收于下方菜单
          </span>
        </div>
      </div>

      {rules.length === 0 ? (
        <div className="text-[11px]" style={{ color: 'var(--text-muted)' }}>
          尚未添加属性条件，点击「＋
          添加筛选条件」自由组合节奏、评分、语言或自定义字段。
        </div>
      ) : (
        <div className="space-y-2">
          {rules.map((rule) => {
            const fieldMeta =
              rule.type === 'field'
                ? customFieldKeys.find((k) => k.key === rule.fieldKey)
                : undefined
            return (
              <div
                key={rule.id}
                className="space-y-2 rounded-lg border p-2.5"
                style={{
                  background: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="text-xs font-semibold">
                    {rule.type === 'field'
                      ? `自定义字段：${rule.fieldKey}`
                      : RULE_TYPE_LABELS[rule.type]}
                  </span>
                  <button
                    type="button"
                    aria-label="移除该筛选条件"
                    onClick={() => onRemoveRule(rule.id)}
                    className="rounded p-0.5 hover:bg-[var(--bg-hover)]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <X className="h-3.5 w-3.5" />
                  </button>
                </div>

                {rule.type === 'bpm' && (
                  <div className="space-y-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      {BPM_FEEL_PRESETS.map((p) => {
                        const active = !rule.customRange && rule.preset === p.id
                        return (
                          <button
                            key={p.id}
                            type="button"
                            onClick={() =>
                              onUpdateRule(rule.id, () => ({
                                ...rule,
                                preset: p.id,
                                min: p.min,
                                max: p.max,
                                customRange: false,
                              }))
                            }
                            className="rounded-md border px-2 py-1 text-[11px] transition"
                            style={{
                              background: active
                                ? 'var(--accent-soft)'
                                : 'var(--bg-surface)',
                              borderColor: active
                                ? 'var(--accent-primary)'
                                : 'var(--border-subtle)',
                              color: active
                                ? 'var(--accent-primary)'
                                : 'var(--text-secondary)',
                              fontWeight: active ? 600 : 400,
                            }}
                          >
                            {p.label}{' '}
                            <span className="opacity-65">{p.rangeLabel}</span>
                          </button>
                        )
                      })}
                      <button
                        type="button"
                        onClick={() =>
                          onUpdateRule(rule.id, () => ({
                            ...rule,
                            customRange: !rule.customRange,
                          }))
                        }
                        className="text-[11px] hover:underline"
                        style={{ color: 'var(--accent-primary)' }}
                      >
                        {rule.customRange ? '收起精确数值' : '微调具体 BPM'}
                      </button>
                    </div>

                    {rule.customRange && (
                      <div className="flex items-center gap-2 text-xs">
                        <input
                          type="number"
                          aria-label="最小 BPM"
                          value={rule.min}
                          min={0}
                          max={300}
                          onChange={(e) =>
                            onUpdateRule(rule.id, () => ({
                              ...rule,
                              preset: null,
                              min: Number(e.target.value) || 0,
                            }))
                          }
                          className="h-7 w-20 rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        />
                        <span>至</span>
                        <input
                          type="number"
                          aria-label="最大 BPM"
                          value={rule.max}
                          min={0}
                          max={300}
                          onChange={(e) =>
                            onUpdateRule(rule.id, () => ({
                              ...rule,
                              preset: null,
                              max: Number(e.target.value) || 300,
                            }))
                          }
                          className="h-7 w-20 rounded border px-2 text-xs"
                          style={{
                            background: 'var(--bg-surface)',
                            borderColor: 'var(--border-subtle)',
                          }}
                        />
                        <span style={{ color: 'var(--text-muted)' }}>BPM</span>
                      </div>
                    )}
                  </div>
                )}

                {rule.type === 'rating' && (
                  <select
                    aria-label="最低星级"
                    value={rule.minStars}
                    onChange={(e) =>
                      onUpdateRule(rule.id, () => ({
                        ...rule,
                        minStars: Number(e.target.value),
                      }))
                    }
                    className="h-7 rounded border px-2 text-xs"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <option value={3}>≥ 3.0 ★（还不错）</option>
                    <option value={3.5}>≥ 3.5 ★</option>
                    <option value={4}>≥ 4.0 ★（高分精选）</option>
                    <option value={4.5}>≥ 4.5 ★（心头爱）</option>
                    <option value={5}>5.0 ★（满分殿堂）</option>
                  </select>
                )}

                {rule.type === 'favorite' && (
                  <select
                    aria-label="红心收藏筛选"
                    value={rule.value ? 'true' : 'false'}
                    onChange={(e) =>
                      onUpdateRule(rule.id, () => ({
                        ...rule,
                        value: e.target.value === 'true',
                      }))
                    }
                    className="h-7 rounded border px-2 text-xs"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <option value="true">仅看已红心收藏</option>
                    <option value="false">排除红心收藏</option>
                  </select>
                )}

                {rule.type === 'lang' && (
                  <div className="flex flex-wrap items-center gap-1.5">
                    <input
                      type="text"
                      value={rule.value}
                      onChange={(e) =>
                        onUpdateRule(rule.id, () => ({
                          ...rule,
                          value: e.target.value,
                        }))
                      }
                      placeholder="如 jp / zh / en / inst"
                      className="h-7 w-36 rounded border px-2 text-xs"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    {['jp', 'zh', 'en', 'kr', 'inst'].map((code) => (
                      <button
                        key={code}
                        type="button"
                        onClick={() =>
                          onUpdateRule(rule.id, () => ({
                            ...rule,
                            value: code,
                          }))
                        }
                        className="rounded border px-2 py-0.5 text-[11px]"
                        style={{
                          background:
                            rule.value === code
                              ? 'var(--accent-soft)'
                              : 'var(--bg-surface)',
                          borderColor:
                            rule.value === code
                              ? 'var(--accent-primary)'
                              : 'var(--border-subtle)',
                          color:
                            rule.value === code
                              ? 'var(--accent-primary)'
                              : 'var(--text-secondary)',
                        }}
                      >
                        {code}
                      </button>
                    ))}
                  </div>
                )}

                {rule.type === 'year' && (
                  <div className="flex items-center gap-2 text-xs">
                    <input
                      type="number"
                      aria-label="起始年份"
                      value={rule.min}
                      onChange={(e) =>
                        onUpdateRule(rule.id, () => ({
                          ...rule,
                          min: Number(e.target.value) || 1900,
                        }))
                      }
                      className="h-7 w-24 rounded border px-2 text-xs"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    <span>至</span>
                    <input
                      type="number"
                      aria-label="结束年份"
                      value={rule.max}
                      onChange={(e) =>
                        onUpdateRule(rule.id, () => ({
                          ...rule,
                          max: Number(e.target.value) || 2099,
                        }))
                      }
                      className="h-7 w-24 rounded border px-2 text-xs"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                  </div>
                )}

                {rule.type === 'format' && (
                  <select
                    aria-label="音频格式"
                    value={rule.value}
                    onChange={(e) =>
                      onUpdateRule(rule.id, () => ({
                        ...rule,
                        value: e.target.value,
                      }))
                    }
                    className="h-7 rounded border px-2 text-xs"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    <option value="flac">FLAC 无损</option>
                    <option value="mp3">MP3</option>
                    <option value="m4a">M4A / AAC</option>
                    <option value="wav">WAV</option>
                    <option value="opus">Opus</option>
                  </select>
                )}

                {rule.type === 'field' && (
                  <div className="space-y-1.5">
                    <input
                      type="text"
                      value={rule.value}
                      onChange={(e) =>
                        onUpdateRule(rule.id, () => ({
                          ...rule,
                          value: e.target.value,
                        }))
                      }
                      placeholder={`输入 ${rule.fieldKey} 的值…`}
                      className="h-7 w-full rounded border px-2 text-xs"
                      style={{
                        background: 'var(--bg-surface)',
                        borderColor: 'var(--border-subtle)',
                      }}
                    />
                    {fieldMeta && fieldMeta.top_values.length > 0 && (
                      <div className="flex flex-wrap gap-1">
                        {fieldMeta.top_values.slice(0, 8).map((val) => (
                          <button
                            key={val}
                            type="button"
                            onClick={() =>
                              onUpdateRule(rule.id, () => ({
                                ...rule,
                                value: val,
                              }))
                            }
                            className="rounded border px-2 py-0.5 text-[11px]"
                            style={{
                              background:
                                rule.value === val
                                  ? 'var(--accent-soft)'
                                  : 'var(--bg-surface)',
                              borderColor:
                                rule.value === val
                                  ? 'var(--accent-primary)'
                                  : 'var(--border-subtle)',
                              color:
                                rule.value === val
                                  ? 'var(--accent-primary)'
                                  : 'var(--text-secondary)',
                            }}
                          >
                            {val}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}

                {(rule.type === 'grouping' ||
                  rule.type === 'artist' ||
                  rule.type === 'album' ||
                  rule.type === 'genre' ||
                  rule.type === 'composer' ||
                  rule.type === 'lyricist' ||
                  rule.type === 'arranger' ||
                  rule.type === 'comment' ||
                  rule.type === 'dir') && (
                  <input
                    type="text"
                    value={rule.value}
                    onChange={(e) =>
                      onUpdateRule(rule.id, () => ({
                        ...rule,
                        value: e.target.value,
                      }))
                    }
                    placeholder="输入筛选关键词…"
                    className="h-7 w-full rounded border px-2 text-xs"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  />
                )}
              </div>
            )
          })}
        </div>
      )}

      {/* 分组可搜索式「＋ 添加筛选条件」弹出菜单 */}
      <div ref={condMenuRef} className="relative pt-0.5">
        <button
          type="button"
          onClick={onToggleCondMenu}
          className="inline-flex h-8 items-center gap-1.5 rounded-lg border border-dashed px-3 text-xs transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
          style={{
            borderColor: 'var(--border-strong)',
            color: 'var(--text-secondary)',
          }}
        >
          <Plus className="h-3.5 w-3.5" />
          <span>添加筛选条件（节奏 / 标准标签 / 自定义字段…）</span>
        </button>

        {condMenuOpen && (
          <div
            className="absolute bottom-9 left-0 z-40 flex max-h-72 w-80 flex-col overflow-hidden rounded-xl border shadow-xl"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
            }}
          >
            <div
              className="border-b p-2"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <input
                type="search"
                value={condSearch}
                onChange={(e) => onCondSearchChange(e.target.value)}
                placeholder="搜索字段（如 bpm、语言、作曲、vtubername…）"
                className="h-7 w-full rounded border px-2.5 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-canvas)',
                  borderColor: 'var(--border-subtle)',
                }}
              />
            </div>
            <div className="overflow-y-auto p-1.5">
              {filteredConditionGroups.length === 0 ? (
                <div
                  className="py-4 text-center text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  没有匹配的字段
                </div>
              ) : (
                filteredConditionGroups.map(([cat, entries]) => (
                  <div key={cat} className="mb-1.5 last:mb-0">
                    <div
                      className="px-2 py-1 text-[10px] font-semibold uppercase"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {cat}
                    </div>
                    {entries.map((entry) => (
                      <button
                        key={`${entry.type}-${entry.fieldKey ?? ''}`}
                        type="button"
                        onClick={() => onAddCondition(entry)}
                        className="flex w-full items-center justify-between rounded-md px-2 py-1.5 text-left text-xs hover:bg-[var(--bg-hover)]"
                      >
                        <span>{entry.label}</span>
                        <span
                          className="font-mono text-[10px]"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {entry.hint}
                        </span>
                      </button>
                    ))}
                  </div>
                ))
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  )
}
