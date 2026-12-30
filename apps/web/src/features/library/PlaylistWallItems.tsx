import {
  ChevronRight,
  Copy,
  Download,
  FolderOpen,
  ImageOff,
  ImagePlus,
  ListMusic,
  MoreHorizontal,
  Play,
  Sparkles,
  Trash2,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import {
  type ExportPathMode,
  PLAYLIST_EXPORT_FORMATS,
  type PlaylistFileFormat,
} from '../../api/client'
import { MOTION_DURATION, MOTION_EASE } from '../../components/MotionPrimitives'
import type { UnifiedPlaylistCard } from './AlbumsAndPlaylistsView'
import { PlaylistCoverCollage } from './PlaylistCoverCollage'
import type { PlaylistTarget } from './PlaylistDetailView'
import {
  formatPlaylistUpdatedDate,
  formatTotalDuration,
} from './playlistWallLayout'

/** 歌单类型徽章（文件夹 / 智能 / 静态；支持悬浮覆盖与行内两种视觉形态）。 */
export function PlaylistKindBadge({
  kind,
  overlay = false,
}: {
  kind: UnifiedPlaylistCard['kind']
  overlay?: boolean
}) {
  const label =
    kind === 'folder' ? '文件夹' : kind === 'smart' ? '智能' : '静态'
  const Icon =
    kind === 'folder' ? FolderOpen : kind === 'smart' ? Sparkles : ListMusic

  if (overlay) {
    return (
      <span
        className="pointer-events-none inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-medium backdrop-blur-md"
        style={{
          background: 'rgba(15, 23, 42, 0.56)',
          color: '#fff',
        }}
      >
        <Icon className="h-2.5 w-2.5" />
        <span>{label}</span>
      </span>
    )
  }

  return (
    <span
      className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px] font-medium"
      style={{
        background:
          kind === 'folder' ? 'var(--accent-soft)' : 'var(--bg-elevated)',
        color:
          kind === 'folder' ? 'var(--accent-primary)' : 'var(--text-muted)',
      }}
    >
      <Icon className="h-2.5 w-2.5" />
      <span>{label}</span>
    </span>
  )
}

export interface PlaylistCardMenuContext {
  openMenuKey: string | null
  exportSubmenuOpen: boolean
  exportPathMode: ExportPathMode
  onToggleMenu: (cardKey: string, isCurrentlyOpen: boolean) => void
  onSetExportSubmenuOpen: (open: boolean) => void
  onSetExportPathMode: (mode: ExportPathMode) => void
  onPlayCard: (card: UnifiedPlaylistCard) => void
  onTriggerCoverUpload: (playlistName: string) => void
  onRemoveCover: (playlistName: string) => void
  onSnapshot: (playlistName: string) => void
  onExport: (
    name: string,
    format: PlaylistFileFormat,
    pathMode: ExportPathMode,
  ) => void
  onDelete: (playlistName: string) => void
  isUploadingCover: boolean
  isRemovingCover: boolean
  isSnapshotting: boolean
  isDeleting: boolean
}

function PlaylistCardMoreMenu({
  card,
  alignBottom = false,
  menu,
}: {
  card: UnifiedPlaylistCard
  alignBottom?: boolean
  menu: PlaylistCardMenuContext
}) {
  const stored = card.stored
  const menuOpen = menu.openMenuKey === card.key
  return (
    <div className="relative">
      <button
        type="button"
        onClick={(e) => {
          e.stopPropagation()
          menu.onToggleMenu(card.key, menuOpen)
        }}
        title="更多操作"
        aria-label={`${card.name} 更多操作`}
        aria-expanded={menuOpen}
        className="rounded-md p-1.5 transition hover:bg-[var(--bg-hover)]"
        style={{
          color: menuOpen ? 'var(--accent-primary)' : 'var(--text-muted)',
        }}
      >
        <MoreHorizontal className="h-4 w-4" />
      </button>

      <AnimatePresence>
        {menuOpen && (
          <m.div
            key="playlist-card-menu"
            role="menu"
            aria-label={`${card.name} 快捷菜单`}
            onClick={(e) => e.stopPropagation()}
            onKeyDown={(e) => e.stopPropagation()}
            initial={{ opacity: 0, y: alignBottom ? 6 : -6, scale: 0.95 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: alignBottom ? 4 : -4, scale: 0.96 }}
            transition={{
              duration: MOTION_DURATION.instant,
              ease: MOTION_EASE,
            }}
            className={`absolute right-0 z-40 w-52 rounded-lg border p-1.5 text-xs shadow-lg ${
              alignBottom ? 'bottom-9' : 'top-9'
            }`}
            style={{
              transformOrigin: alignBottom ? 'bottom right' : 'top right',
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-strong)',
              boxShadow: 'var(--shadow-overlay)',
            }}
          >
            {menu.exportSubmenuOpen && stored ? (
              <div>
                <div
                  className="mb-1.5 flex items-center justify-between border-b px-1.5 pb-1.5 text-[11px]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  <button
                    type="button"
                    onClick={() => menu.onSetExportSubmenuOpen(false)}
                    className="font-medium hover:underline"
                    style={{ color: 'var(--accent-primary)' }}
                  >
                    ← 返回
                  </button>
                  <div className="flex gap-1">
                    {(
                      [
                        ['relative', '相对'],
                        ['absolute', '绝对'],
                      ] as const
                    ).map(([mode, label]) => (
                      <button
                        key={mode}
                        type="button"
                        onClick={() => menu.onSetExportPathMode(mode)}
                        className="rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background:
                            menu.exportPathMode === mode
                              ? 'var(--accent-soft)'
                              : 'var(--bg-elevated)',
                          color:
                            menu.exportPathMode === mode
                              ? 'var(--accent-primary)'
                              : 'var(--text-muted)',
                        }}
                      >
                        {label}
                      </button>
                    ))}
                  </div>
                </div>
                <div className="space-y-0.5">
                  {PLAYLIST_EXPORT_FORMATS.map((opt) => (
                    <button
                      key={opt.format}
                      type="button"
                      onClick={() =>
                        menu.onExport(
                          stored.name,
                          opt.format,
                          menu.exportPathMode,
                        )
                      }
                      className="flex w-full flex-col rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                    >
                      <span className="font-medium">{opt.label}</span>
                      <span
                        className="text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {opt.description}
                      </span>
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              <div className="space-y-0.5">
                <button
                  type="button"
                  role="menuitem"
                  onClick={() => menu.onPlayCard(card)}
                  className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                >
                  <Play className="h-3.5 w-3.5 opacity-80" />
                  <span>立即播放</span>
                </button>

                {stored && (
                  <>
                    <button
                      type="button"
                      role="menuitem"
                      disabled={menu.isUploadingCover}
                      onClick={() => menu.onTriggerCoverUpload(stored.name)}
                      className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                    >
                      <ImagePlus className="h-3.5 w-3.5 opacity-80" />
                      <span>
                        {stored.cover_blob_sha256
                          ? '更换封面'
                          : '上传自定义封面'}
                      </span>
                    </button>

                    {stored.cover_blob_sha256 && (
                      <button
                        type="button"
                        role="menuitem"
                        disabled={menu.isRemovingCover}
                        onClick={() => menu.onRemoveCover(stored.name)}
                        className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                      >
                        <ImageOff className="h-3.5 w-3.5 opacity-80" />
                        <span>清除自定义封面</span>
                      </button>
                    )}

                    {(stored.kind === 'folder' || stored.kind === 'smart') && (
                      <button
                        type="button"
                        role="menuitem"
                        disabled={menu.isSnapshotting}
                        onClick={() => menu.onSnapshot(stored.name)}
                        className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)] disabled:opacity-50"
                      >
                        <Copy className="h-3.5 w-3.5 opacity-80" />
                        <span>另存为静态歌单</span>
                      </button>
                    )}

                    <button
                      type="button"
                      role="menuitem"
                      onClick={() => menu.onSetExportSubmenuOpen(true)}
                      className="flex w-full items-center justify-between rounded px-2 py-1.5 text-left hover:bg-[var(--bg-hover)]"
                    >
                      <span className="inline-flex items-center gap-2">
                        <Download className="h-3.5 w-3.5 opacity-80" />
                        <span>导出歌单</span>
                      </span>
                      <ChevronRight className="h-3 w-3 opacity-60" />
                    </button>

                    {(stored.kind === 'static' || stored.kind === 'folder') && (
                      <div
                        className="mt-1 border-t pt-1"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        <button
                          type="button"
                          role="menuitem"
                          disabled={menu.isDeleting}
                          onClick={() => menu.onDelete(stored.name)}
                          className="flex w-full items-center gap-2 rounded px-2 py-1.5 text-left text-red-500 hover:bg-red-500/10 disabled:opacity-50"
                        >
                          <Trash2 className="h-3.5 w-3.5" />
                          <span>删除歌单</span>
                        </button>
                      </div>
                    )}
                  </>
                )}
              </div>
            )}
          </m.div>
        )}
      </AnimatePresence>
    </div>
  )
}

interface PlaylistWallListRowProps {
  card: UnifiedPlaylistCard
  alignBottom: boolean
  onSelectTarget: (target: PlaylistTarget) => void
  menu: PlaylistCardMenuContext
}

/** 紧凑详情列表视图的单行歌单项。 */
export function PlaylistWallListRow({
  card,
  alignBottom,
  onSelectTarget,
  menu,
}: PlaylistWallListRowProps) {
  return (
    <div
      className="group grid h-full grid-cols-[minmax(0,1fr)_88px_88px_108px_104px_82px] items-center gap-2 rounded-[10px] border px-3 transition hover:border-[var(--border-strong)] hover:bg-[var(--bg-hover)]/45"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <button
        type="button"
        onClick={() => onSelectTarget(card.target)}
        className="flex min-w-0 items-center gap-3 text-left"
      >
        <PlaylistCoverCollage
          name={card.name}
          kind={card.kind}
          customCoverUrl={card.customCoverUrl}
          coverSongIds={card.coverSongIds}
          compact
          className="h-11 w-11 shrink-0 rounded-md"
        />
        <div className="min-w-0 flex-1">
          <div className="truncate text-[13px] font-semibold">{card.name}</div>
          <div
            className="truncate text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            {card.subtitle}
          </div>
        </div>
      </button>

      <div>
        <PlaylistKindBadge kind={card.kind} />
      </div>

      <div
        className="font-mono-num text-right text-xs"
        style={{ color: 'var(--text-secondary)' }}
      >
        {card.count} 首
      </div>

      <div
        className="font-mono-num text-right text-xs"
        style={{ color: 'var(--text-muted)' }}
      >
        {formatTotalDuration(card.totalDurationSeconds)}
      </div>

      <div
        className="font-mono-num text-right text-[11px]"
        style={{ color: 'var(--text-muted)' }}
      >
        {formatPlaylistUpdatedDate(card.updatedAt)}
      </div>

      <div className="flex items-center justify-end gap-0.5">
        <button
          type="button"
          onClick={() => menu.onPlayCard(card)}
          title={`播放 ${card.name}`}
          aria-label={`播放 ${card.name}`}
          className="rounded-md p-1.5 opacity-80 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] hover:opacity-100"
          style={{ color: 'var(--text-secondary)' }}
        >
          <Play className="h-3.5 w-3.5 fill-current" />
        </button>
        <PlaylistCardMoreMenu
          card={card}
          alignBottom={alignBottom}
          menu={menu}
        />
      </div>
    </div>
  )
}

interface PlaylistWallGridCardProps {
  card: UnifiedPlaylistCard
  alignBottom: boolean
  onSelectTarget: (target: PlaylistTarget) => void
  menu: PlaylistCardMenuContext
}

/** 封面大卡片墙视图的单张歌单卡片。 */
export function PlaylistWallGridCard({
  card,
  alignBottom,
  onSelectTarget,
  menu,
}: PlaylistWallGridCardProps) {
  return (
    <div
      className="melo-card-lift group relative flex flex-col rounded-[12px] border p-2.5 hover:border-[var(--border-strong)]"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      {/* 1:1 大封面（支持自定义高清图与 0~4 张自适应智能拼贴） */}
      <div className="relative aspect-square w-full overflow-hidden rounded-[8px]">
        <button
          type="button"
          onClick={() => onSelectTarget(card.target)}
          aria-label={`打开歌单 ${card.name}`}
          className="block h-full w-full text-left"
        >
          <PlaylistCoverCollage
            name={card.name}
            kind={card.kind}
            customCoverUrl={card.customCoverUrl}
            coverSongIds={card.coverSongIds}
            className="h-full w-full transition duration-300 group-hover:scale-[1.03]"
          />
        </button>

        {/* 右上角轻盈类型微标 */}
        <div className="absolute top-2 right-2">
          <PlaylistKindBadge kind={card.kind} overlay />
        </div>

        {/* 悬停右下角醒目圆形「一键播放」 */}
        <button
          type="button"
          onClick={(e) => {
            e.stopPropagation()
            menu.onPlayCard(card)
          }}
          title={`一键播放 ${card.name}`}
          aria-label={`播放 ${card.name}`}
          className="melo-pressable absolute right-2.5 bottom-2.5 flex h-10 w-10 translate-y-1.5 items-center justify-center rounded-full opacity-0 shadow-lg transition duration-200 group-hover:translate-y-0 group-hover:opacity-100 focus:translate-y-0 focus:opacity-100"
          style={{
            background: 'var(--accent-primary)',
            color: '#fff',
          }}
        >
          <Play className="ml-0.5 h-4 w-4 fill-current" />
        </button>
      </div>

      {/* 底部精简信息区 + 右侧 `···` 快捷菜单 */}
      <div className="mt-2.5 flex items-start justify-between gap-1.5 px-0.5">
        <button
          type="button"
          onClick={() => onSelectTarget(card.target)}
          className="min-w-0 flex-1 text-left"
        >
          <div className="truncate text-[13px] font-semibold">{card.name}</div>
          <div
            className="font-mono-num mt-0.5 flex items-center gap-1 truncate text-[11px]"
            style={{ color: 'var(--text-muted)' }}
          >
            <span>{card.count} 首</span>
            <span className="opacity-45">·</span>
            <span>{formatTotalDuration(card.totalDurationSeconds)}</span>
          </div>
        </button>
        <PlaylistCardMoreMenu
          card={card}
          alignBottom={alignBottom}
          menu={menu}
        />
      </div>
    </div>
  )
}
