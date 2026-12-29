import { useMutation, useQueryClient } from '@tanstack/react-query'
import {
  CheckCircle2,
  FileText,
  Image as ImageIcon,
  Lock,
  PackageCheck,
  Search,
  Trash2,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import { createApiClient, unwrapApiData } from '../../api/client'
import type { components } from '../../api/schema'

type SidecarPackPreview = components['schemas']['SidecarPackPreview']
type PackSidecarsResult = components['schemas']['PackSidecarsResult']
type SidecarAfterPackAction = components['schemas']['SidecarAfterPackAction']

interface SidecarPackPanelProps {
  onNotify: (msg: string) => void
}

/**
 * 曲库旁置 Sidecar（外置封面与逐字歌词）扫描预览与一键打包内嵌整理工具：
 * - 先只读扫描曲库所有外置 `.ttml/.yrc/.qrc/.eslrc/.lrcx/.lrc/.txt` 与单曲同名/目录封面；
 * - 预览清单清晰标出只读锁定曲目、歌词格式与封面范围；
 * - 一键打包内嵌严格走原子临时文件 + lofty 回读校验，只读曲库自动跳过，原旁置文件可选保留或安全移入系统回收站。
 *
 * # 参数
 * - `onNotify`：Toast 通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function SidecarPackPanel({ onNotify }: SidecarPackPanelProps) {
  const queryClient = useQueryClient()
  const [preview, setPreview] = useState<SidecarPackPreview | null>(null)
  const [selectedIds, setSelectedIds] = useState<number[]>([])
  const [packLyrics, setPackLyrics] = useState(true)
  const [packCover, setPackCover] = useState(true)
  const [overwriteEmbedded, setOverwriteEmbedded] = useState(false)
  const [afterPack, setAfterPack] = useState<SidecarAfterPackAction>('keep')
  const [lastResult, setLastResult] = useState<PackSidecarsResult | null>(null)

  const scanMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/library/sidecars/scan', {
        params: { query: { limit: 5000 } },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (data) => {
      setPreview(data)
      setLastResult(null)
      setSelectedIds(
        data.items
          .filter((item) => !item.read_only)
          .map((item) => item.song_id),
      )
      onNotify(
        data.candidate_count > 0
          ? `✓ 扫描完成：发现 ${data.candidate_count} 首曲目含旁置 Sidecar`
          : '✓ 扫描完成：当前曲库未发现待打包的旁置 Sidecar 文件',
      )
    },
    onError: (err) => {
      onNotify(`扫描失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const packMutation = useMutation({
    mutationFn: async () => {
      if (selectedIds.length === 0) {
        throw new Error('请先勾选至少一首可写曲目')
      }
      const api = createApiClient()
      const resp = await api.POST('/api/library/sidecars/pack', {
        body: {
          song_ids: selectedIds,
          pack_lyrics: packLyrics,
          pack_cover: packCover,
          overwrite_embedded: overwriteEmbedded,
          after_pack: afterPack,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setLastResult(res)
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-albums'] })
      void queryClient.invalidateQueries({ queryKey: ['song-lyrics'] })
      onNotify(
        `✓ 打包完成：成功内嵌 ${res.packed_songs} 首（歌词 ${res.embedded_lyrics_count}、封面 ${res.embedded_cover_count}，回收站 ${res.trashed_files} 个）`,
      )
    },
    onError: (err) => {
      onNotify(`打包失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const writableItems = useMemo(
    () => (preview?.items ?? []).filter((item) => !item.read_only),
    [preview],
  )
  const selectedSet = useMemo(() => new Set(selectedIds), [selectedIds])

  const toggleSelect = (songId: number) => {
    setSelectedIds((prev) =>
      prev.includes(songId)
        ? prev.filter((id) => id !== songId)
        : [...prev, songId],
    )
  }

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <div className="flex items-center gap-2 font-semibold">
            <PackageCheck
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
            <span>旁置封面与歌词（Sidecar）整理与打包</span>
          </div>
          <p
            className="mt-1 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            默认 <strong>Sidecar 优先于音频内嵌</strong>，支持逐字歌词（
            <code className="font-mono-num">
              .ttml / .yrc / .qrc / .eslrc / .lrcx / .lrc / .txt
            </code>
            ）与单曲同名 /
            目录级封面（大小写不敏感）。需要便携打包时，可先预览再一键原子内嵌进音频本体。
          </p>
        </div>

        <button
          type="button"
          disabled={scanMutation.isPending}
          onClick={() => scanMutation.mutate()}
          className="melo-pressable inline-flex h-8 shrink-0 items-center gap-1.5 rounded-md border px-3 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-55"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <Search className="h-3.5 w-3.5" />
          <span>
            {scanMutation.isPending ? '正在扫描 Sidecar…' : '扫描旁置资源预览'}
          </span>
        </button>
      </div>

      {preview && (
        <div className="mt-3 space-y-3">
          {/* 汇总指标 */}
          <div className="flex flex-wrap items-center gap-2 text-xs">
            <span
              className="font-mono-num rounded-md border px-2 py-1"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              已检查 {preview.total_songs_checked} 首
            </span>
            <span
              className="font-mono-num rounded-md border px-2 py-1"
              style={{
                background: 'var(--accent-soft)',
                borderColor: 'var(--accent-primary)',
                color: 'var(--accent-primary)',
              }}
            >
              命中 {preview.candidate_count} 首（歌词{' '}
              {preview.lyrics_sidecar_count} · 封面{' '}
              {preview.cover_sidecar_count}）
            </span>
            {preview.read_only_count > 0 && (
              <span
                className="font-mono-num inline-flex items-center gap-1 rounded-md border px-2 py-1"
                style={{
                  borderColor: 'rgba(245, 158, 11, 0.45)',
                  background: 'rgba(245, 158, 11, 0.08)',
                  color: '#d97706',
                }}
              >
                <Lock className="h-3 w-3" />
                只读保护跳过 {preview.read_only_count} 首
              </span>
            )}
          </div>

          {preview.items.length > 0 && (
            <>
              {/* 候选列表预览 */}
              <div
                className="max-h-60 overflow-y-auto rounded-lg border"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                }}
              >
                <div
                  className="sticky top-0 flex items-center justify-between border-b px-3 py-1.5 text-[11px]"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-muted)',
                  }}
                >
                  <span>
                    已勾选 {selectedIds.length} / {writableItems.length}{' '}
                    首可写曲目
                  </span>
                  {writableItems.length > 0 && (
                    <button
                      type="button"
                      onClick={() =>
                        setSelectedIds(
                          selectedIds.length === writableItems.length
                            ? []
                            : writableItems.map((i) => i.song_id),
                        )
                      }
                      className="text-[11px] hover:underline"
                      style={{ color: 'var(--accent-primary)' }}
                    >
                      {selectedIds.length === writableItems.length
                        ? '取消全选'
                        : '全选可写曲目'}
                    </button>
                  )}
                </div>

                <div className="divide-y divide-[var(--border-subtle)]">
                  {preview.items.map((item) => {
                    const checked = selectedSet.has(item.song_id)
                    return (
                      <label
                        key={item.song_id}
                        className={`flex items-center justify-between gap-2 px-3 py-2 text-xs ${
                          item.read_only
                            ? 'cursor-not-allowed opacity-60'
                            : 'cursor-pointer hover:bg-[var(--bg-hover)]'
                        }`}
                      >
                        <div className="flex min-w-0 items-center gap-2">
                          <input
                            type="checkbox"
                            disabled={item.read_only}
                            checked={checked}
                            onChange={() => toggleSelect(item.song_id)}
                            className="h-3.5 w-3.5 shrink-0 accent-[var(--accent-primary)]"
                          />
                          <div className="min-w-0">
                            <div className="truncate font-medium">
                              {item.title}
                              {item.artist ? (
                                <span
                                  className="ml-1.5 font-normal"
                                  style={{ color: 'var(--text-secondary)' }}
                                >
                                  - {item.artist}
                                </span>
                              ) : null}
                            </div>
                            <div
                              className="truncate text-[10.5px]"
                              style={{ color: 'var(--text-muted)' }}
                            >
                              {item.audio_path}
                            </div>
                          </div>
                        </div>

                        <div className="flex shrink-0 flex-wrap items-center justify-end gap-1 text-[10.5px]">
                          {item.lyrics_format && (
                            <span
                              className="inline-flex items-center gap-1 rounded border px-1.5 py-0.5"
                              style={{
                                borderColor: 'var(--border-subtle)',
                                background: 'var(--bg-surface)',
                                color: 'var(--text-secondary)',
                              }}
                              title={item.lyrics_path ?? undefined}
                            >
                              <FileText className="h-3 w-3" />.
                              {item.lyrics_format}
                              {item.has_embedded_lyrics ? '（已有内嵌）' : ''}
                            </span>
                          )}
                          {item.cover_path && (
                            <span
                              className="inline-flex items-center gap-1 rounded border px-1.5 py-0.5"
                              style={{
                                borderColor: 'var(--border-subtle)',
                                background: 'var(--bg-surface)',
                                color: 'var(--text-secondary)',
                              }}
                              title={item.cover_path}
                            >
                              <ImageIcon className="h-3 w-3" />
                              {item.cover_scope === 'track'
                                ? '单曲封面'
                                : '目录封面'}
                              {item.has_embedded_cover ? '（已有内嵌）' : ''}
                            </span>
                          )}
                          {item.read_only && (
                            <span
                              className="inline-flex items-center gap-0.5 rounded px-1.5 py-0.5"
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
                      </label>
                    )
                  })}
                </div>
              </div>

              {/* 打包选项与操作 */}
              <div className="flex flex-wrap items-center justify-between gap-3 pt-1">
                <div className="flex flex-wrap items-center gap-3 text-xs">
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={packLyrics}
                      onChange={(e) => setPackLyrics(e.target.checked)}
                      className="accent-[var(--accent-primary)]"
                    />
                    <span>内嵌歌词</span>
                  </label>
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={packCover}
                      onChange={(e) => setPackCover(e.target.checked)}
                      className="accent-[var(--accent-primary)]"
                    />
                    <span>内嵌封面</span>
                  </label>
                  <label className="inline-flex cursor-pointer items-center gap-1.5">
                    <input
                      type="checkbox"
                      checked={overwriteEmbedded}
                      onChange={(e) => setOverwriteEmbedded(e.target.checked)}
                      className="accent-[var(--accent-primary)]"
                    />
                    <span>覆盖已有内嵌</span>
                  </label>
                  <label className="inline-flex items-center gap-1.5">
                    <span style={{ color: 'var(--text-muted)' }}>
                      打包后原文件：
                    </span>
                    <select
                      value={afterPack}
                      onChange={(e) =>
                        setAfterPack(e.target.value as SidecarAfterPackAction)
                      }
                      className="h-7 rounded border px-2 text-[11px] outline-none"
                      style={{
                        background: 'var(--bg-elevated)',
                        borderColor: 'var(--border-subtle)',
                        color: 'var(--text-primary)',
                      }}
                    >
                      <option value="keep">保留原旁置文件（推荐）</option>
                      <option value="trash">
                        移入系统回收站（共享封面自动保护）
                      </option>
                    </select>
                  </label>
                </div>

                <button
                  type="button"
                  disabled={
                    packMutation.isPending ||
                    selectedIds.length === 0 ||
                    (!packLyrics && !packCover)
                  }
                  onClick={() => packMutation.mutate()}
                  className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                  style={{
                    background: 'var(--accent-primary)',
                    color: '#fff',
                  }}
                >
                  {afterPack === 'trash' ? (
                    <Trash2 className="h-3.5 w-3.5" />
                  ) : (
                    <PackageCheck className="h-3.5 w-3.5" />
                  )}
                  <span>
                    {packMutation.isPending
                      ? '正在原子打包内嵌…'
                      : `一键打包内嵌 (${selectedIds.length})`}
                  </span>
                </button>
              </div>
            </>
          )}

          {lastResult && (
            <div
              className="flex flex-wrap items-center gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              <CheckCircle2
                className="h-4 w-4 shrink-0"
                style={{ color: 'var(--signal-exclusive)' }}
              />
              <span>
                成功内嵌 <strong>{lastResult.packed_songs}</strong> 首（歌词{' '}
                {lastResult.embedded_lyrics_count} · 封面{' '}
                {lastResult.embedded_cover_count}），回收站移入{' '}
                {lastResult.trashed_files} 个，跳过已有{' '}
                {lastResult.skipped_existing}、只读跳过{' '}
                {lastResult.skipped_read_only}
                {lastResult.error_count > 0
                  ? `，失败 ${lastResult.error_count}`
                  : ''}
                {lastResult.kept_shared_covers.length > 0
                  ? `，保留共享目录封面 ${lastResult.kept_shared_covers.length} 个`
                  : ''}
                。
              </span>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
