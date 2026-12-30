import { ChevronDown, ChevronUp, ShieldAlert, Tag } from 'lucide-react'
import type { ReactNode } from 'react'
import {
  formatMetadataSourceLabel,
  METADATA_STRATEGY_OPTIONS,
  type MetadataSaveStrategy,
} from './tagEditorPolicy'

interface TagBasicAndExtendedFormProps {
  hasMetadataOverlay?: boolean
  title: string
  onTitleChange: (value: string) => void
  artist: string
  onArtistChange: (value: string) => void
  album: string
  onAlbumChange: (value: string) => void
  genre: string
  onGenreChange: (value: string) => void
  showExtendedFields: boolean
  onToggleExtendedFields: () => void
  yearText: string
  onYearTextChange: (value: string) => void
  bpmText: string
  onBpmTextChange: (value: string) => void
  language: string
  onLanguageChange: (value: string) => void
  grouping: string
  onGroupingChange: (value: string) => void
  composer: string
  onComposerChange: (value: string) => void
  lyricist: string
  onLyricistChange: (value: string) => void
  arranger: string
  onArrangerChange: (value: string) => void
  comment: string
  onCommentChange: (value: string) => void
  metadataStrategy: MetadataSaveStrategy
  onSelectMetadataStrategy: (strategy: MetadataSaveStrategy) => void
  metadataDestHint: string
  /** 嵌入在扩展字段与元数据保存策略之间的自定义标签与 KV 区域。 */
  children?: ReactNode
}

/**
 * 歌曲信息抽屉分区一：基础元数据（标题 / 艺人 / 专辑 / 流派）、折叠标准扩展音乐标签及本次元数据保存策略。
 */
export function TagBasicAndExtendedForm({
  hasMetadataOverlay,
  title,
  onTitleChange,
  artist,
  onArtistChange,
  album,
  onAlbumChange,
  genre,
  onGenreChange,
  showExtendedFields,
  onToggleExtendedFields,
  yearText,
  onYearTextChange,
  bpmText,
  onBpmTextChange,
  language,
  onLanguageChange,
  grouping,
  onGroupingChange,
  composer,
  onComposerChange,
  lyricist,
  onLyricistChange,
  arranger,
  onArrangerChange,
  comment,
  onCommentChange,
  metadataStrategy,
  onSelectMetadataStrategy,
  metadataDestHint,
  children,
}: TagBasicAndExtendedFormProps) {
  return (
    /* 分区一：基础元数据（标题 / 艺人 / 专辑 / 流派） */
    <section
      className="space-y-2.5 rounded-lg border p-3"
      style={{
        background: 'var(--bg-elevated)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-1.5 text-xs font-semibold">
          <Tag
            className="h-3.5 w-3.5"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>基础元数据（标题 / 艺人 / 专辑 / 流派）</span>
        </div>
        <span
          className="rounded px-1.5 py-0.5 text-[10.5px] font-medium"
          style={{
            background: hasMetadataOverlay
              ? 'var(--accent-soft)'
              : 'var(--bg-surface)',
            color: hasMetadataOverlay
              ? 'var(--accent-primary)'
              : 'var(--text-secondary)',
          }}
        >
          当前来源：
          {formatMetadataSourceLabel(hasMetadataOverlay)}
        </span>
      </div>

      <label className="flex flex-col gap-1">
        <span
          className="text-[11px]"
          style={{ color: 'var(--text-secondary)' }}
        >
          标题
        </span>
        <input
          value={title}
          onChange={(e) => onTitleChange(e.target.value)}
          className="rounded-md border px-2.5 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        />
      </label>

      <div className="grid grid-cols-3 gap-2">
        <label className="flex flex-col gap-1">
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            艺人
          </span>
          <input
            value={artist}
            onChange={(e) => onArtistChange(e.target.value)}
            placeholder="保持原值"
            className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>
        <label className="flex flex-col gap-1">
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            专辑
          </span>
          <input
            value={album}
            onChange={(e) => onAlbumChange(e.target.value)}
            placeholder="保持原值"
            className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>
        <label className="flex flex-col gap-1">
          <span
            className="text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            流派
          </span>
          <input
            value={genre}
            onChange={(e) => onGenreChange(e.target.value)}
            placeholder="保持原值"
            className="rounded-md border px-2 py-1.5 text-xs outline-none focus:border-[var(--accent-primary)]"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
        </label>
      </div>

      {/* 折叠式标准扩展音乐标签（规范帧：Year / BPM / Language / Grouping / 词曲编 / 备注） */}
      <div
        className="rounded-md border p-2.5"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <button
          type="button"
          onClick={onToggleExtendedFields}
          className="flex w-full items-center justify-between text-[11px] font-medium"
          style={{ color: 'var(--text-secondary)' }}
        >
          <span>
            标准扩展字段（年份 / BPM / 语言 / Grouping 主分类 / 词曲编）
          </span>
          {showExtendedFields ? (
            <ChevronUp className="h-3.5 w-3.5" />
          ) : (
            <ChevronDown className="h-3.5 w-3.5" />
          )}
        </button>

        {showExtendedFields && (
          <div className="mt-2.5 space-y-2">
            <div className="grid grid-cols-3 gap-2">
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  发行年份
                </span>
                <input
                  type="number"
                  value={yearText}
                  onChange={(e) => onYearTextChange(e.target.value)}
                  placeholder="如 2019"
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  BPM 节奏
                </span>
                <input
                  type="number"
                  value={bpmText}
                  onChange={(e) => onBpmTextChange(e.target.value)}
                  placeholder="如 158"
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  语言 (Language)
                </span>
                <input
                  value={language}
                  onChange={(e) => onLanguageChange(e.target.value)}
                  placeholder="jp / zh / en"
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
            </div>

            <label className="flex flex-col gap-0.5">
              <span
                className="text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
                主分类 Grouping（物理目录归属锚点，支持多级如 Vtuber/AZKi）
              </span>
              <input
                value={grouping}
                onChange={(e) => onGroupingChange(e.target.value)}
                placeholder="如 Vtuber/AZKi 或 AnimeSongs"
                className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              />
            </label>

            <div className="grid grid-cols-3 gap-2">
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  作曲
                </span>
                <input
                  value={composer}
                  onChange={(e) => onComposerChange(e.target.value)}
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  作词
                </span>
                <input
                  value={lyricist}
                  onChange={(e) => onLyricistChange(e.target.value)}
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
              <label className="flex flex-col gap-0.5">
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  编曲
                </span>
                <input
                  value={arranger}
                  onChange={(e) => onArrangerChange(e.target.value)}
                  className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                  }}
                />
              </label>
            </div>

            <label className="flex flex-col gap-0.5">
              <span
                className="text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
                备注 (Comment)
              </span>
              <input
                value={comment}
                onChange={(e) => onCommentChange(e.target.value)}
                placeholder="出处、版本说明…"
                className="rounded border px-2 py-1 text-xs outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              />
            </label>
          </div>
        )}
      </div>

      {children}

      <div className="space-y-1.5 pt-0.5">
        <div className="flex items-center justify-between text-[11px]">
          <span style={{ color: 'var(--text-muted)' }}>本次元数据保存策略</span>
          <span style={{ color: 'var(--text-muted)' }}>
            绝不重命名或移动磁盘路径
          </span>
        </div>
        <div className="grid grid-cols-2 gap-1.5">
          {METADATA_STRATEGY_OPTIONS.map((opt) => {
            const active = metadataStrategy === opt.id
            const Icon = opt.icon
            return (
              <button
                key={opt.id}
                type="button"
                aria-pressed={active}
                onClick={() => onSelectMetadataStrategy(opt.id)}
                className="melo-pressable flex items-center justify-center gap-1 rounded-md border py-1.5 text-[11px] font-medium"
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
                }}
              >
                <Icon className="h-3 w-3 shrink-0" />
                <span>{opt.label}</span>
              </button>
            )
          })}
        </div>
        <div
          className="flex items-start gap-1.5 rounded border px-2 py-1 text-[10.5px]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <ShieldAlert className="mt-0.5 h-3 w-3 shrink-0 opacity-75" />
          <span>落盘目标：{metadataDestHint}</span>
        </div>
      </div>
    </section>
  )
}
