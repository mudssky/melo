import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Database,
  Eye,
  FileText,
  HardDrive,
  Image as ImageIcon,
  Lock,
  RefreshCw,
  Tag,
  Trash2,
  UploadCloud,
} from 'lucide-react'
import { useState } from 'react'
import {
  bumpSongArtworkRevision,
  createApiClient,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema'

type MetadataOverlayPatch = components['schemas']['MetadataOverlayPatch']
type OverlayWritebackResult = components['schemas']['OverlayWritebackResult']

function formatMetadataOverlaySummary(
  patch?: MetadataOverlayPatch | null,
): string | null {
  if (!patch) return null
  const parts: string[] = []
  if (patch.title) parts.push(`标题: ${patch.title}`)
  if (patch.artist) parts.push(`艺人: ${patch.artist}`)
  if (patch.album) parts.push(`专辑: ${patch.album}`)
  if (patch.genre) parts.push(`流派: ${patch.genre}`)
  if (patch.track_no != null) parts.push(`曲目号: ${patch.track_no}`)
  if (patch.disc_no != null) parts.push(`碟号: ${patch.disc_no}`)
  return parts.length > 0 ? parts.join(' · ') : null
}

interface StorageCachePanelProps {
  onNotify: (msg: string) => void
}

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB']
  let val = bytes
  let idx = 0
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024
    idx += 1
  }
  return `${val >= 100 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`
}

function formatBlobKindLabel(kind: string): string {
  switch (kind) {
    case 'playlist_cover':
      return '歌单自定义封面'
    case 'artwork_overlay':
      return '只读覆盖层封面'
    case 'lyrics_overlay':
      return '只读覆盖层歌词'
    case 'custom_font':
      return '自定义歌词字体'
    default:
      return kind
  }
}

/**
 * 设置页「存储与缓存」双分区管理面板：
 * 1. 应用真源资产（`data_dir/blobs`，OpenDAL `services-fs` 内容寻址，永不 LRU 淘汰）：
 *    展示按类别拆分的 Blob 占用、孤儿 Blob 安全 GC 清理，以及只读曲库覆写清单与解除只读后的一键批量回写；
 * 2. 可重建缓存（`cache_dir`，受 LRU 容量上限管理）：
 *    清晰展示封面缩略图缓存与流式转码缓存的实时占用与容量上限。
 *
 * # 参数
 * - `onNotify`：Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function StorageCachePanel({ onNotify }: StorageCachePanelProps) {
  const queryClient = useQueryClient()
  const [dryRunPreview, setDryRunPreview] =
    useState<OverlayWritebackResult | null>(null)

  const {
    data: overview,
    isLoading,
    refetch: refetchOverview,
  } = useQuery({
    queryKey: ['storage-overview'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/storage/overview')
      return unwrapApiData(resp)
    },
  })

  const { data: overlays, refetch: refetchOverlays } = useQuery({
    queryKey: ['storage-overlays'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/storage/overlays')
      return unwrapApiData(resp)
    },
  })

  const gcMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.POST('/api/storage/blobs/gc')
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      onNotify(
        res.deleted_blobs > 0
          ? `✓ 已安全回收 ${res.deleted_blobs} 个孤儿 Blob，释放 ${formatBytes(res.freed_bytes)}`
          : '✓ 当前没有可清理的孤儿 Blob',
      )
    },
    onError: (err) => {
      onNotify(`清理失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const writebackMutation = useMutation({
    mutationFn: async (dryRun: boolean) => {
      const api = createApiClient()
      const resp = await api.POST('/api/storage/overlays/writeback', {
        body: { gc_orphans: true, dry_run: dryRun },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      if (res.dry_run) {
        setDryRunPreview(res)
        onNotify(
          `✓ 预演完成：可写回 ${res.written_songs} 首，只读跳过 ${res.skipped_read_only} 首（未修改任何文件）`,
        )
        return
      }
      setDryRunPreview(null)
      if (res.written_songs > 0) {
        bumpSongArtworkRevision()
      }
      void queryClient.invalidateQueries({ queryKey: ['storage-overview'] })
      void queryClient.invalidateQueries({ queryKey: ['storage-overlays'] })
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-albums'] })
      void queryClient.invalidateQueries({ queryKey: ['song-detail'] })
      void queryClient.invalidateQueries({ queryKey: ['song-lyrics'] })
      onNotify(
        res.written_songs > 0
          ? `✓ 已批量回写 ${res.written_songs} 首曲目至音频本体并清理 ${res.gc_deleted_blobs} 个释放的覆盖层 Blob`
          : res.skipped_read_only > 0
            ? `暂未回写：有 ${res.skipped_read_only} 首所在曲库仍处于只读保护`
            : '当前没有可回写的覆盖层',
      )
    },
    onError: (err) => {
      onNotify(`回写失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const writableOverlayCount =
    (overlays?.total_songs ?? 0) - (overlays?.read_only_count ?? 0)

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="flex items-center gap-2 font-semibold">
            <Database
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>存储与缓存（Blob 资产底座 vs LRU 缓存）</span>
          </div>
          <p
            className="mt-0.5 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            音频本体坚守本地曲库直读；歌单封面、只读覆盖层等非音轨真源资产统一存入{' '}
            <code className="font-mono-num">OpenDAL BlobStore</code>
            （永不自动淘汰），与可重建缓存物理隔离。
          </p>
        </div>
        <button
          type="button"
          onClick={() => {
            void refetchOverview()
            void refetchOverlays()
          }}
          className="melo-pressable inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] hover:bg-[var(--bg-hover)]"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-secondary)',
          }}
        >
          <RefreshCw className="h-3 w-3" />
          <span>刷新统计</span>
        </button>
      </div>

      {isLoading || !overview ? (
        <div className="py-4 text-xs" style={{ color: 'var(--text-muted)' }}>
          正在读取存储与缓存占用…
        </div>
      ) : (
        <div className="grid grid-cols-1 gap-3 md:grid-cols-2">
          {/* 左卡：不可丢应用真源资产（data_dir/blobs） */}
          <div
            className="flex flex-col justify-between gap-3 rounded-lg border p-3"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="space-y-2">
              <div className="flex items-center justify-between gap-2">
                <span className="text-xs font-semibold">
                  应用数据 · Blob 真源资产
                </span>
                <span
                  className="font-mono-num rounded px-1.5 py-0.5 text-[10.5px]"
                  style={{
                    background: 'var(--accent-soft)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  OpenDAL · {overview.blob_backend}
                </span>
              </div>

              <div className="flex items-baseline gap-2">
                <span className="font-mono-num text-lg font-semibold">
                  {formatBytes(overview.total_blob_bytes)}
                </span>
                <span
                  className="font-mono-num text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  共 {overview.total_blobs} 个内容寻址对象
                </span>
              </div>

              <div
                className="truncate text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
                title={overview.blob_dir}
              >
                目录：{overview.blob_dir}
              </div>

              {overview.by_kind.length > 0 && (
                <div className="space-y-1 pt-1 text-[11px]">
                  {overview.by_kind.map((item) => (
                    <div
                      key={item.kind}
                      className="flex items-center justify-between"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      <span>{formatBlobKindLabel(item.kind)}</span>
                      <span className="font-mono-num">
                        {item.count} 项 · {formatBytes(item.bytes)}
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <div
              className="flex items-center justify-between gap-2 border-t pt-2.5 text-[11px]"
              style={{ borderColor: 'var(--border-subtle)' }}
            >
              <span style={{ color: 'var(--text-secondary)' }}>
                孤儿 Blob：
                <strong className="font-mono-num text-[var(--text-primary)]">
                  {overview.orphan_blobs}
                </strong>{' '}
                个（{formatBytes(overview.orphan_blob_bytes)}）
              </span>
              <button
                type="button"
                disabled={gcMutation.isPending || overview.orphan_blobs === 0}
                onClick={() => gcMutation.mutate()}
                className="melo-pressable inline-flex items-center gap-1 rounded border px-2 py-1 text-[11px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Trash2 className="h-3 w-3" />
                <span>{gcMutation.isPending ? '清理中…' : '安全 GC 清理'}</span>
              </button>
            </div>
          </div>

          {/* 右卡：可重建缓存（cache_dir，受 LRU 上限管理） */}
          <div
            className="flex flex-col justify-between gap-3 rounded-lg border p-3"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="space-y-3">
              <div className="flex items-center justify-between gap-2">
                <span className="flex items-center gap-1.5 text-xs font-semibold">
                  <HardDrive className="h-3.5 w-3.5 opacity-75" />
                  <span>可重建缓存（LRU 自动管理）</span>
                </span>
                <span
                  className="text-[10.5px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  随时可重建 · 不入备份
                </span>
              </div>

              {[
                { label: '封面与缩略图缓存', bucket: overview.cover_cache },
                { label: '流式按需转码缓存', bucket: overview.transcode_cache },
              ].map(({ label, bucket }) => {
                const pct =
                  bucket.max_bytes > 0
                    ? Math.min(
                        100,
                        Math.round(
                          (bucket.total_bytes / bucket.max_bytes) * 100,
                        ),
                      )
                    : 0
                return (
                  <div key={label} className="space-y-1">
                    <div className="flex items-center justify-between text-[11.5px]">
                      <span style={{ color: 'var(--text-secondary)' }}>
                        {label}
                      </span>
                      <span className="font-mono-num">
                        {formatBytes(bucket.total_bytes)} /{' '}
                        {formatBytes(bucket.max_bytes)}（{bucket.file_count}{' '}
                        文件）
                      </span>
                    </div>
                    <div
                      className="h-1.5 w-full overflow-hidden rounded-full"
                      style={{ background: 'var(--bg-surface)' }}
                    >
                      <div
                        className="h-full rounded-full transition-[width]"
                        style={{
                          width: `${pct}%`,
                          background: 'var(--accent-primary)',
                        }}
                      />
                    </div>
                    <div
                      className="truncate text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                      title={bucket.dir}
                    >
                      {bucket.dir}
                    </div>
                  </div>
                )
              })}
            </div>

            <div
              className="border-t pt-2.5 text-[10.5px] leading-relaxed"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              此处展示服务端存储与转码缓存；Web 端重播自动复用浏览器原生 HTTP
              磁盘缓存，本地离线缓存池由桌面端提供。
            </div>
          </div>
        </div>
      )}

      {/* 本地覆盖层待同步清单（基础元数据 / 封面 / 歌词）与按需批量回写 */}
      {overlays && overlays.total_songs > 0 && (
        <div
          className="mt-3 rounded-lg border p-3"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="text-xs">
              <span className="font-semibold">
                待同步本地覆盖层（{overlays.total_songs} 首曲目）
              </span>
              <span
                className="ml-2 text-[11px]"
                style={{ color: 'var(--text-secondary)' }}
              >
                {writableOverlayCount > 0
                  ? `${writableOverlayCount} 首可原子写回音频本体`
                  : '全部处于只读保护，关闭对应曲库只读开关后可一键回写'}
              </span>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                disabled={writebackMutation.isPending}
                onClick={() => writebackMutation.mutate(true)}
                className="melo-pressable inline-flex items-center gap-1 rounded-md border px-2 py-1 text-[11px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Eye className="h-3 w-3" />
                <span>预览待写回</span>
              </button>
              <button
                type="button"
                disabled={
                  writebackMutation.isPending || writableOverlayCount === 0
                }
                onClick={() => writebackMutation.mutate(false)}
                className="melo-pressable inline-flex items-center gap-1.5 rounded-md px-2.5 py-1 text-[11px] font-medium disabled:opacity-45"
                style={{
                  background: 'var(--accent-primary)',
                  color: '#fff',
                }}
              >
                <UploadCloud className="h-3.5 w-3.5" />
                <span>
                  {writebackMutation.isPending
                    ? '正在处理…'
                    : `一键批量写回音频本体 (${writableOverlayCount})`}
                </span>
              </button>
            </div>
          </div>

          {dryRunPreview && (
            <div
              className="mt-2 rounded border px-2.5 py-1.5 text-[11px]"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--accent-primary)',
                color: 'var(--text-secondary)',
              }}
            >
              预演计划：将原子写回{' '}
              <strong className="text-[var(--text-primary)]">
                {dryRunPreview.written_songs}
              </strong>{' '}
              首（基础元数据{' '}
              {dryRunPreview.items.filter((i) => i.wrote_metadata).length} ·
              歌词 {dryRunPreview.items.filter((i) => i.wrote_lyrics).length} ·
              封面 {dryRunPreview.items.filter((i) => i.wrote_artwork).length}
              ），只读跳过 {dryRunPreview.skipped_read_only} 首。
            </div>
          )}

          <div className="mt-2 max-h-48 space-y-1 overflow-y-auto text-[11px]">
            {overlays.items.map((item) => {
              const metaSummary = formatMetadataOverlaySummary(
                item.metadata_overlay,
              )
              return (
                <div
                  key={item.song_id}
                  className="flex items-center justify-between gap-2 rounded border px-2.5 py-1.5"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="min-w-0 flex-1">
                    <div className="truncate">
                      <span className="font-medium">{item.title}</span>
                      {item.artist && (
                        <span
                          className="ml-1.5"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          - {item.artist}
                        </span>
                      )}
                    </div>
                    {metaSummary && (
                      <div
                        className="truncate text-[10px]"
                        style={{ color: 'var(--text-secondary)' }}
                        title={metaSummary}
                      >
                        {metaSummary}
                      </div>
                    )}
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {item.has_metadata_overlay && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: 'var(--accent-primary)',
                          background: 'var(--accent-soft)',
                          color: 'var(--accent-primary)',
                        }}
                      >
                        <Tag className="h-2.5 w-2.5" />
                        基础元数据
                      </span>
                    )}
                    {item.has_lyrics_overlay && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <FileText className="h-2.5 w-2.5" />
                        歌词{item.lyrics_format ? `.${item.lyrics_format}` : ''}
                      </span>
                    )}
                    {item.has_artwork_overlay && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded border px-1.5 py-0.5 text-[10px]"
                        style={{
                          borderColor: 'var(--border-subtle)',
                          color: 'var(--text-secondary)',
                        }}
                      >
                        <ImageIcon className="h-2.5 w-2.5" />
                        封面
                      </span>
                    )}
                    {item.read_only && (
                      <span
                        className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5 text-[10px]"
                        style={{
                          background: 'rgba(245, 158, 11, 0.12)',
                          color: '#d97706',
                        }}
                      >
                        <Lock className="h-2.5 w-2.5" />
                        只读
                      </span>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        </div>
      )}
    </div>
  )
}
