import {
  CheckCircle2,
  Copy,
  EyeOff,
  FileAudio,
  Heart,
  Lock,
  Pause,
  Play,
  Star,
  Trash2,
  Undo2,
} from 'lucide-react'
import { formatDuration } from '../../lib/format'
import {
  analyzeDuplicateGroupContext,
  type DuplicateGroup,
  type DuplicateTrackItem,
  formatAudioSpecBadge,
  getDuplicateMatchMeta,
} from './duplicatesUtils'

interface DuplicateGroupCardProps {
  group: DuplicateGroup
  selectedKeepIds?: number[]
  primaryMergeTargetId?: number
  currentTrackId: number | null
  isPlaying: boolean
  isConfirming: boolean
  mergeMetadata: boolean
  dismissKeptPairs: boolean
  dismissPending: boolean
  undismissPending: boolean
  resolvePending: boolean
  onToggleKeepTrack: (group: DuplicateGroup, songId: number) => void
  onPreviewPlay: (group: DuplicateGroup, track: DuplicateTrackItem) => void
  onCopyPath: (path: string) => void
  onDismiss: (input: { songIds: number[]; reason?: string }) => void
  onUndismiss: (songIds: number[]) => void
  onStartConfirm: (groupId: string) => void
  onCancelConfirm: () => void
  onChangeMergeMetadata: (checked: boolean) => void
  onChangePrimaryMergeTarget: (groupId: string, songId: number) => void
  onChangeDismissKeptPairs: (checked: boolean) => void
  onResolve: (input: {
    keepSongId: number
    keptSongIds: number[]
    removeSongIds: number[]
    mergeMetadata: boolean
    dismissKeptPairs: boolean
  }) => void
}

/**
 * 单组重复曲目卡片：
 * - 展示命中来源徽章、跨专辑/不同艺人上下文提醒与组级忽略/撤销按钮；
 * - 支持多选勾选保留曲目、AB 一键试听、复制路径与推荐保留标注；
 * - 底部提供安全处置条，支持全部保留免打扰、0 选保护与移入隔离回收站二次确认。
 */
export function DuplicateGroupCard({
  group,
  selectedKeepIds,
  primaryMergeTargetId,
  currentTrackId,
  isPlaying,
  isConfirming,
  mergeMetadata,
  dismissKeptPairs,
  dismissPending,
  undismissPending,
  resolvePending,
  onToggleKeepTrack,
  onPreviewPlay,
  onCopyPath,
  onDismiss,
  onUndismiss,
  onStartConfirm,
  onCancelConfirm,
  onChangeMergeMetadata,
  onChangePrimaryMergeTarget,
  onChangeDismissKeptPairs,
  onResolve,
}: DuplicateGroupCardProps) {
  const badge = getDuplicateMatchMeta(group.match_kind, group.similarity)
  const ctx = analyzeDuplicateGroupContext(group)
  const keptIdsRaw = selectedKeepIds ?? [group.recommended_keep_song_id]
  const keptSet = new Set(keptIdsRaw)
  const keptTracks = group.tracks.filter((t) => keptSet.has(t.song_id))
  const keptIds = keptTracks.map((t) => t.song_id)
  const removeTargets = group.tracks.filter((t) => !keptSet.has(t.song_id))
  const primaryKeepId =
    primaryMergeTargetId && keptSet.has(primaryMergeTargetId)
      ? primaryMergeTargetId
      : (keptIds[0] ?? group.recommended_keep_song_id)
  const hasReadOnlyTarget = removeTargets.some((t) => t.read_only)
  const groupSongIds = group.tracks.map((t) => t.song_id)
  const defaultDismissReason = ctx.isDifferentArtist
    ? '不同艺人版本（保留）'
    : ctx.isCrossAlbum
      ? '不同专辑同曲（共同保留）'
      : '用户确认为不同版本（非重复）'

  return (
    <div
      className="overflow-hidden rounded-xl border"
      style={{
        background: 'var(--bg-surface)',
        borderColor: group.dismissed
          ? 'var(--border-subtle)'
          : 'var(--border-strong)',
        opacity: group.dismissed ? 0.78 : 1,
      }}
    >
      {/* 分组头 */}
      <div
        className="flex flex-wrap items-center justify-between gap-2 border-b px-3.5 py-2"
        style={{
          background: 'var(--bg-canvas)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span
            className="inline-flex items-center rounded-full px-2 py-0.5 text-[11px] font-medium"
            style={{
              background:
                badge.tone === 'exact'
                  ? 'rgba(234, 179, 8, 0.16)'
                  : badge.tone === 'acoustid'
                    ? 'rgba(59, 130, 246, 0.14)'
                    : 'var(--accent-soft)',
              color:
                badge.tone === 'exact'
                  ? '#b45309'
                  : badge.tone === 'acoustid'
                    ? '#2563eb'
                    : 'var(--accent-primary)',
            }}
          >
            {badge.label}
          </span>
          {ctx.isCrossAlbum && (
            <span
              title={`涉及多张专辑：${ctx.distinctAlbums.join(' / ')}`}
              className="inline-flex items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium"
              style={{
                background: 'rgba(99, 102, 241, 0.12)',
                color: '#4f46e5',
              }}
            >
              跨专辑
            </span>
          )}
          {ctx.isDifferentArtist && (
            <span
              title={`涉及不同艺人（可能是翻唱或同伴奏版本）：${ctx.distinctArtists.join(' / ')}`}
              className="inline-flex items-center rounded-full px-2 py-0.5 text-[10.5px] font-medium"
              style={{
                background: 'rgba(244, 63, 94, 0.12)',
                color: '#e11d48',
              }}
            >
              不同艺人
            </span>
          )}
          <span className="truncate text-xs font-semibold">
            {group.tracks[0]?.title ?? '重复曲目组'}
          </span>
          <span
            className="font-mono-num text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            {group.tracks.length} 个版本 · 已选保留 {keptIds.length} 首
          </span>
          {group.dismissed && (
            <span
              className="rounded px-1.5 py-0.5 text-[10px]"
              style={{
                background: 'var(--bg-elevated)',
                color: 'var(--text-muted)',
              }}
            >
              已忽略
            </span>
          )}
        </div>

        <div className="flex items-center gap-1.5">
          {group.dismissed ? (
            <button
              type="button"
              disabled={undismissPending}
              onClick={() => onUndismiss(groupSongIds)}
              className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <Undo2 className="h-3 w-3" />
              <span>撤销忽略</span>
            </button>
          ) : (
            <button
              type="button"
              disabled={dismissPending}
              onClick={() =>
                onDismiss({
                  songIds: groupSongIds,
                  reason: defaultDismissReason,
                })
              }
              className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-xs hover:bg-[var(--bg-hover)]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <EyeOff className="h-3 w-3" />
              <span>全部保留（忽略）</span>
            </button>
          )}
        </div>
      </div>

      {/* 组内曲目对比列表（多选复选框：勾选 = 保留，取消勾选 = 待移出） */}
      <div className="divide-y divide-[var(--border-subtle)]">
        {group.tracks.map((track) => {
          const isSelectedKeep = keptSet.has(track.song_id)
          const isPlayingThis = currentTrackId === track.song_id && isPlaying

          return (
            <div
              key={track.song_id}
              className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-2.5 text-xs transition"
              style={{
                background: isSelectedKeep
                  ? 'color-mix(in srgb, var(--accent-soft) 40%, transparent)'
                  : 'transparent',
              }}
            >
              <div className="flex min-w-0 flex-1 items-start gap-2.5">
                <input
                  type="checkbox"
                  checked={isSelectedKeep}
                  onChange={() => onToggleKeepTrack(group, track.song_id)}
                  aria-label={`保留 ${track.title}（${track.format ?? ''}）`}
                  title={
                    isSelectedKeep
                      ? '已选保留（取消勾选则移入回收站）'
                      : '未勾选（勾选可与其他版本共同保留）'
                  }
                  className="mt-1 accent-[var(--accent-primary)]"
                />

                <button
                  type="button"
                  onClick={() => onPreviewPlay(group, track)}
                  title={isPlayingThis ? '暂停试听' : '试听该版本'}
                  aria-label={
                    isPlayingThis
                      ? `暂停试听 ${track.title}`
                      : `试听 ${track.title}`
                  }
                  className="melo-pressable mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center rounded-full border transition hover:border-[var(--accent-primary)]"
                  style={{
                    background: isPlayingThis
                      ? 'var(--accent-primary)'
                      : 'var(--bg-canvas)',
                    borderColor: isPlayingThis
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    color: isPlayingThis ? '#fff' : 'var(--text-secondary)',
                  }}
                >
                  {isPlayingThis ? (
                    <Pause className="h-3 w-3 fill-current" />
                  ) : (
                    <Play className="ml-0.5 h-3 w-3 fill-current" />
                  )}
                </button>

                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <span className="truncate font-medium">{track.title}</span>
                    {track.recommended_keep && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                        style={{
                          background: 'rgba(16, 185, 129, 0.14)',
                          color: '#059669',
                        }}
                      >
                        推荐保留
                      </span>
                    )}
                    {isSelectedKeep && !track.recommended_keep && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                        style={{
                          background: 'var(--accent-soft)',
                          color: 'var(--accent-primary)',
                        }}
                      >
                        共同保留
                      </span>
                    )}
                    {!isSelectedKeep && !track.read_only && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'rgba(239, 68, 68, 0.1)',
                          color: '#dc2626',
                        }}
                      >
                        待移出
                      </span>
                    )}
                    {track.read_only && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-elevated)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        <Lock className="h-2.5 w-2.5" />
                        只读
                      </span>
                    )}
                  </div>

                  <div
                    className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    <span>{track.artist || '未知艺人'}</span>
                    {track.album && <span>· {track.album}</span>}
                    {track.duration_seconds != null && (
                      <span className="font-mono-num">
                        · {formatDuration(track.duration_seconds)}
                      </span>
                    )}
                  </div>

                  <div className="mt-1 flex flex-wrap items-center gap-1.5 text-[11px]">
                    <span
                      className="font-mono-num inline-flex items-center gap-1 rounded px-1.5 py-0.5"
                      style={{
                        background: 'var(--bg-elevated)',
                        color: 'var(--text-primary)',
                      }}
                    >
                      <FileAudio className="h-3 w-3 opacity-70" />
                      {formatAudioSpecBadge(track)}
                    </span>
                    {track.has_embedded_artwork && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-elevated)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        封面
                      </span>
                    )}
                    {track.has_lyrics && (
                      <span
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'var(--bg-elevated)',
                          color: 'var(--text-muted)',
                        }}
                      >
                        歌词
                      </span>
                    )}
                    {track.is_favorite && (
                      <span className="inline-flex items-center gap-0.5 text-[#e5486d]">
                        <Heart className="h-3 w-3 fill-current" />
                        已喜欢
                      </span>
                    )}
                    {track.rating > 0 && (
                      <span className="inline-flex items-center gap-0.5 text-amber-500">
                        <Star className="h-3 w-3 fill-current" />
                        {(track.rating / 2).toFixed(1)}
                      </span>
                    )}
                    {track.play_count > 0 && (
                      <span
                        className="font-mono-num"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        播 {track.play_count} 次
                      </span>
                    )}
                  </div>

                  <div
                    className="mt-1 flex items-center gap-1.5 text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <span className="truncate font-mono">
                      {track.relative_path || track.path}
                    </span>
                    <button
                      type="button"
                      onClick={() => onCopyPath(track.path)}
                      title="复制完整路径"
                      aria-label={`复制路径 ${track.path}`}
                      className="shrink-0 rounded p-0.5 hover:bg-[var(--bg-hover)] hover:text-[var(--text-primary)]"
                    >
                      <Copy className="h-3 w-3" />
                    </button>
                  </div>
                </div>
              </div>
            </div>
          )
        })}
      </div>

      {/* 分组底部安全处置条：支持全选保留（免打扰）、多选保留部分移出、以及 0 选保护 */}
      {!group.dismissed &&
        (removeTargets.length === 0 ||
          keptIds.length === 0 ||
          !hasReadOnlyTarget) && (
          <div
            className="flex flex-wrap items-center justify-between gap-2 border-t px-3.5 py-2 text-xs"
            style={{
              background: 'var(--bg-canvas)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            {keptIds.length === 0 ? (
              <span className="text-[11px] text-amber-600 dark:text-amber-400">
                请至少勾选保留 1 首曲目，再执行清理。
              </span>
            ) : removeTargets.length === 0 ? (
              <>
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  已全部勾选保留（共 {keptIds.length}{' '}
                  首）：不会移出任何文件，可直接记为非重复免打扰。
                </span>
                <button
                  type="button"
                  disabled={dismissPending}
                  onClick={() =>
                    onDismiss({
                      songIds: groupSongIds,
                      reason: defaultDismissReason,
                    })
                  }
                  className="melo-pressable inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium hover:bg-[var(--bg-hover)]"
                  style={{
                    borderColor: 'var(--accent-primary)',
                    background: 'var(--accent-soft)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  <CheckCircle2 className="h-3.5 w-3.5" />
                  <span>全部保留（标记为非重复）</span>
                </button>
              </>
            ) : isConfirming ? (
              <div className="flex w-full flex-col gap-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-medium text-amber-600 dark:text-amber-400">
                    确认保留 {keptIds.length} 首，将未勾选的{' '}
                    {removeTargets.length} 首移入隔离回收站？
                  </span>
                  <div className="flex items-center gap-2">
                    <button
                      type="button"
                      onClick={onCancelConfirm}
                      className="rounded-md border px-2.5 py-1 text-xs hover:bg-[var(--bg-hover)]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      取消
                    </button>
                    <button
                      type="button"
                      disabled={resolvePending}
                      onClick={() =>
                        onResolve({
                          keepSongId: primaryKeepId,
                          keptSongIds: keptIds,
                          removeSongIds: removeTargets.map((t) => t.song_id),
                          mergeMetadata,
                          dismissKeptPairs,
                        })
                      }
                      className="melo-pressable inline-flex items-center gap-1 rounded-md px-3 py-1 text-xs font-medium text-white disabled:opacity-50"
                      style={{ background: '#dc2626' }}
                    >
                      <Trash2 className="h-3.5 w-3.5" />
                      <span>确认移入回收站</span>
                    </button>
                  </div>
                </div>

                <div className="flex flex-wrap items-center gap-x-4 gap-y-1.5 text-[11px]">
                  <label className="inline-flex items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={mergeMetadata}
                      onChange={(e) => onChangeMergeMetadata(e.target.checked)}
                      className="accent-[var(--accent-primary)]"
                    />
                    <span>自动合并收藏、评分、歌单引用与听歌记录</span>
                  </label>

                  {keptTracks.length >= 2 && mergeMetadata && (
                    <label className="inline-flex items-center gap-1.5">
                      <span style={{ color: 'var(--text-muted)' }}>合并至</span>
                      <select
                        value={primaryKeepId}
                        onChange={(e) =>
                          onChangePrimaryMergeTarget(
                            group.group_id,
                            Number(e.target.value),
                          )
                        }
                        className="h-6 rounded border px-1.5 text-[11px] outline-none"
                        style={{
                          background: 'var(--bg-surface)',
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-primary)',
                        }}
                      >
                        {keptTracks.map((t) => (
                          <option key={t.song_id} value={t.song_id}>
                            #{t.song_id} {t.album || t.title}（
                            {t.format?.toUpperCase() || 'AUDIO'}）
                          </option>
                        ))}
                      </select>
                    </label>
                  )}

                  {keptTracks.length >= 2 && (
                    <label className="inline-flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={dismissKeptPairs}
                        onChange={(e) =>
                          onChangeDismissKeptPairs(e.target.checked)
                        }
                        className="accent-[var(--accent-primary)]"
                      />
                      <span>
                        将共同保留的 {keptTracks.length} 首自动标记为非重复
                      </span>
                    </label>
                  )}
                </div>
              </div>
            ) : (
              <>
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  已选保留 {keptIds.length} 首，其余 {removeTargets.length}{' '}
                  首可安全移入隔离回收站（不永久删除，支持自动合并歌单与听歌记录）。
                </span>
                <button
                  type="button"
                  onClick={() => onStartConfirm(group.group_id)}
                  className="melo-pressable inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium hover:bg-red-500/10"
                  style={{
                    borderColor: 'rgba(220, 38, 38, 0.35)',
                    color: '#dc2626',
                  }}
                >
                  <Trash2 className="h-3.5 w-3.5" />
                  <span>归并并移入回收站</span>
                </button>
              </>
            )}
          </div>
        )}
    </div>
  )
}
