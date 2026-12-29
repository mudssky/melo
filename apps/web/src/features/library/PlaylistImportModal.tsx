import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  ArrowUp,
  CheckCircle2,
  FileAudio,
  Folder,
  FolderSearch,
  Upload,
  X,
  XCircle,
} from 'lucide-react'
import { useState } from 'react'
import {
  type BatchImportServerDirResponse,
  createApiClient,
  type ImportConflictStrategy,
  type PlaylistImportPreviewResult,
  unwrapApiData,
} from '../../api/client'

type ImportTab = 'upload' | 'server'
type PreviewFilter = 'all' | 'matched' | 'ambiguous' | 'missing'

interface PlaylistImportModalProps {
  open: boolean
  onClose: () => void
  onNotify: (msg: string) => void
}

/**
 * 5 格式手动歌单导入弹窗（支持 M3U/M3U8、Melo JSON、PLS、XSPF、CSV）：
 * - 本地文件上传 / 文本粘贴 → Dry-Run 匹配预览 → 确认入库；
 * - 服务端目录浏览（受 `browse_allowed_roots` 白名单保护）→ 单文件 Dry-Run 或多文件一键批量导入。
 *
 * # 参数
 * - `open`：是否打开弹窗
 * - `onClose`：关闭回调
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function PlaylistImportModal({
  open,
  onClose,
  onNotify,
}: PlaylistImportModalProps) {
  const queryClient = useQueryClient()
  const [tab, setTab] = useState<ImportTab>('upload')
  const [rawContent, setRawContent] = useState('')
  const [fileName, setFileName] = useState('')
  const [prefixFrom, setPrefixFrom] = useState('')
  const [prefixTo, setPrefixTo] = useState('')
  const [conflictStrategy, setConflictStrategy] =
    useState<ImportConflictStrategy>('rename')

  // 服务端浏览状态
  const [serverPath, setServerPath] = useState('')
  const [selectedServerFiles, setSelectedServerFiles] = useState<Set<string>>(
    () => new Set(),
  )
  const [batchResult, setBatchResult] =
    useState<BatchImportServerDirResponse | null>(null)

  // Dry-Run 预览状态
  const [preview, setPreview] = useState<PlaylistImportPreviewResult | null>(
    null,
  )
  const [targetName, setTargetName] = useState('')
  const [previewFilter, setPreviewFilter] = useState<PreviewFilter>('all')

  const { data: serverBrowse, isLoading: serverLoading } = useQuery({
    queryKey: ['server-playlist-files', serverPath],
    enabled: open && tab === 'server',
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/playlists/import/server-files', {
        params: {
          query: serverPath ? { path: serverPath } : {},
        },
      })
      return unwrapApiData(resp)
    },
  })

  const previewMutation = useMutation({
    mutationFn: async (input: {
      content?: string
      serverPath?: string
      fileName?: string
    }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/import/preview', {
        body: {
          content: input.content ?? null,
          server_path: input.serverPath ?? null,
          file_name: input.fileName ?? null,
          path_prefix_from: prefixFrom.trim() || null,
          path_prefix_to: prefixTo.trim() || null,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setBatchResult(null)
      setPreview(res)
      setTargetName(res.suggested_name)
      setPreviewFilter('all')
    },
    onError: (err) => {
      onNotify(
        `解析预览失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const commitMutation = useMutation({
    mutationFn: async () => {
      if (!preview) throw new Error('请先解析预览歌单')
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/import', {
        body: {
          name: targetName.trim(),
          description: preview.description ?? null,
          song_ids: preview.matched_song_ids,
          conflict_strategy: conflictStrategy,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      if (res.skipped) {
        onNotify(`已按冲突策略跳过同名歌单「${res.name}」`)
      } else {
        onNotify(`✓ 已导入歌单「${res.name}」（${res.imported_count} 首）`)
      }
      setPreview(null)
      onClose()
    },
    onError: (err) => {
      onNotify(`导入失败：${err instanceof Error ? err.message : String(err)}`)
    },
  })

  const batchImportMutation = useMutation({
    mutationFn: async (input: { dirPath: string; fileNames: string[] }) => {
      const api = createApiClient()
      const resp = await api.POST('/api/playlists/import/server-dir', {
        body: {
          dir_path: input.dirPath,
          file_names: input.fileNames,
          path_prefix_from: prefixFrom.trim() || null,
          path_prefix_to: prefixTo.trim() || null,
          conflict_strategy: conflictStrategy,
        },
      })
      return unwrapApiData(resp)
    },
    onSuccess: (res) => {
      setPreview(null)
      setBatchResult(res)
      void queryClient.invalidateQueries({ queryKey: ['playlists'] })
      onNotify(
        `✓ 批量导入完成：新建/更新 ${res.imported_playlists} 个歌单，共 ${res.imported_songs} 首歌曲`,
      )
    },
    onError: (err) => {
      onNotify(
        `批量导入失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  if (!open) return null

  const handleFileSelected = async (file: File | null) => {
    if (!file) return
    const text = await file.text()
    setFileName(file.name)
    setRawContent(text)
    previewMutation.mutate({ content: text, fileName: file.name })
  }

  const filteredEntries = preview
    ? preview.entries.filter((entry) =>
        previewFilter === 'all' ? true : entry.status === previewFilter,
      )
    : []

  const serverFiles = serverBrowse?.files ?? []
  const currentServerDir = serverBrowse?.current_path ?? ''

  return (
    <div className="fixed inset-0 z-[65] flex items-center justify-center p-4">
      <button
        type="button"
        aria-label="关闭导入歌单弹窗"
        onClick={onClose}
        className="fixed inset-0 bg-black/40 backdrop-blur-xs"
      />
      <div
        role="dialog"
        aria-label="导入歌单"
        className="relative z-10 flex max-h-[88vh] w-[720px] max-w-full flex-col overflow-hidden rounded-[14px] border"
        style={{
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-strong)',
          boxShadow: 'var(--shadow-overlay)',
        }}
      >
        {/* Header */}
        <div
          className="flex items-center justify-between border-b px-4 py-3"
          style={{ borderColor: 'var(--border-subtle)' }}
        >
          <div>
            <h2 className="text-sm font-semibold">导入歌单</h2>
            <p
              className="mt-0.5 text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              支持 M3U/M3U8、Melo JSON、PLS、XSPF、CSV，自动识别 Windows/macOS
              旧路径并剥离前缀匹配
            </p>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="关闭"
            className="rounded p-1 hover:bg-[var(--bg-hover)]"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        {/* Mode Tabs & Common Options */}
        <div
          className="flex flex-wrap items-center justify-between gap-2 border-b px-4 py-2"
          style={{
            borderColor: 'var(--border-subtle)',
            background: 'var(--bg-canvas)',
          }}
        >
          <div className="flex items-center gap-1">
            <button
              type="button"
              onClick={() => {
                setTab('upload')
                setBatchResult(null)
              }}
              className="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium"
              style={{
                background:
                  tab === 'upload' ? 'var(--accent-soft)' : 'transparent',
                color:
                  tab === 'upload'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Upload className="h-3.5 w-3.5" />
              <span>上传本地文件</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setTab('server')
                setPreview(null)
              }}
              className="inline-flex items-center gap-1.5 rounded-md px-3 py-1.5 text-xs font-medium"
              style={{
                background:
                  tab === 'server' ? 'var(--accent-soft)' : 'transparent',
                color:
                  tab === 'server'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <FolderSearch className="h-3.5 w-3.5" />
              <span>从服务端目录导入</span>
            </button>
          </div>

          <div className="flex items-center gap-2 text-[11px]">
            <label className="flex items-center gap-1.5">
              <span style={{ color: 'var(--text-muted)' }}>重名策略</span>
              <select
                value={conflictStrategy}
                onChange={(e) =>
                  setConflictStrategy(e.target.value as ImportConflictStrategy)
                }
                className="h-7 rounded border px-1.5 text-xs outline-none"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <option value="rename">自动重命名</option>
                <option value="replace">覆盖静态歌单</option>
                <option value="skip">跳过同名</option>
              </select>
            </label>
          </div>
        </div>

        {/* Body */}
        <div className="flex-1 space-y-4 overflow-y-auto p-4">
          {/* 可选旧路径前缀映射 */}
          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
            <input
              value={prefixFrom}
              onChange={(e) => setPrefixFrom(e.target.value)}
              placeholder="可选：旧盘符前缀（如 D:\BaiduSyncdisk\MusicLibrary）"
              className="h-8 rounded-md border px-2.5 text-xs outline-none"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            <input
              value={prefixTo}
              onChange={(e) => setPrefixTo(e.target.value)}
              placeholder="可选：替换为新前缀（留空默认按相对路径自动匹配）"
              className="h-8 rounded-md border px-2.5 text-xs outline-none"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
          </div>

          {tab === 'upload' && (
            <div className="space-y-3">
              <div className="flex flex-wrap items-center gap-2">
                <label
                  className="inline-flex cursor-pointer items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs font-medium hover:bg-[var(--bg-hover)]"
                  style={{
                    borderColor: 'var(--border-strong)',
                    background: 'var(--bg-elevated)',
                  }}
                >
                  <Upload className="h-3.5 w-3.5" />
                  <span>选择歌单文件</span>
                  <input
                    type="file"
                    accept=".m3u,.m3u8,.pls,.xspf,.csv,.json,text/plain"
                    className="hidden"
                    onChange={(e) =>
                      void handleFileSelected(e.target.files?.[0] ?? null)
                    }
                  />
                </label>
                {fileName && (
                  <span
                    className="text-xs"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    已选：{fileName}
                  </span>
                )}
              </div>

              <textarea
                rows={4}
                value={rawContent}
                onChange={(e) => setRawContent(e.target.value)}
                placeholder="或直接粘贴 M3U8 / JSON / PLS / XSPF / CSV 文本内容…"
                className="font-mono-num w-full rounded-md border p-2.5 text-xs outline-none"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />

              <div className="flex justify-end">
                <button
                  type="button"
                  disabled={!rawContent.trim() || previewMutation.isPending}
                  onClick={() =>
                    previewMutation.mutate({
                      content: rawContent,
                      fileName: fileName || undefined,
                    })
                  }
                  className="rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                  style={{
                    background: 'var(--text-primary)',
                    color: 'var(--bg-surface)',
                  }}
                >
                  {previewMutation.isPending ? '匹配中…' : '解析并预览匹配'}
                </button>
              </div>
            </div>
          )}

          {tab === 'server' && (
            <div className="space-y-3">
              <div
                className="flex items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
                style={{
                  borderColor: 'var(--border-subtle)',
                  background: 'var(--bg-elevated)',
                }}
              >
                <span className="font-mono-num truncate">
                  {currentServerDir || '允许访问的根目录'}
                </span>
                {serverBrowse?.parent_path != null && (
                  <button
                    type="button"
                    onClick={() => {
                      setServerPath(serverBrowse.parent_path ?? '')
                      setSelectedServerFiles(new Set())
                    }}
                    className="inline-flex shrink-0 items-center gap-1 rounded border px-2 py-0.5 text-[11px] hover:bg-[var(--bg-hover)]"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <ArrowUp className="h-3 w-3" />
                    <span>上级</span>
                  </button>
                )}
              </div>

              {serverLoading ? (
                <div
                  className="py-8 text-center text-xs"
                  style={{ color: 'var(--text-muted)' }}
                >
                  正在读取服务端目录…
                </div>
              ) : (
                <div
                  className="max-h-56 overflow-y-auto rounded-lg border"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  {(serverBrowse?.directories ?? []).map((dir) => (
                    <button
                      key={dir.path}
                      type="button"
                      onClick={() => {
                        setServerPath(dir.path)
                        setSelectedServerFiles(new Set())
                      }}
                      className="flex w-full items-center gap-2 border-b px-3 py-2 text-left text-xs last:border-b-0 hover:bg-[var(--bg-hover)]"
                      style={{ borderColor: 'var(--border-subtle)' }}
                    >
                      <Folder
                        className="h-3.5 w-3.5 shrink-0"
                        style={{ color: 'var(--accent-primary)' }}
                      />
                      <span className="truncate font-medium">{dir.name}</span>
                    </button>
                  ))}

                  {serverFiles.map((file) => {
                    const checked = selectedServerFiles.has(file.name)
                    return (
                      <div
                        key={file.path}
                        className="flex items-center justify-between gap-2 border-b px-3 py-2 text-xs last:border-b-0 hover:bg-[var(--bg-hover)]"
                        style={{ borderColor: 'var(--border-subtle)' }}
                      >
                        <label className="flex min-w-0 flex-1 cursor-pointer items-center gap-2">
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={() => {
                              setSelectedServerFiles((prev) => {
                                const next = new Set(prev)
                                if (next.has(file.name)) next.delete(file.name)
                                else next.add(file.name)
                                return next
                              })
                            }}
                          />
                          <FileAudio
                            className="h-3.5 w-3.5 shrink-0"
                            style={{ color: 'var(--text-secondary)' }}
                          />
                          <span className="truncate">{file.name}</span>
                          <span
                            className="rounded px-1.5 py-0.5 text-[10px] uppercase"
                            style={{
                              background: 'var(--bg-elevated)',
                              color: 'var(--text-muted)',
                            }}
                          >
                            {file.format}
                          </span>
                        </label>
                        <button
                          type="button"
                          onClick={() =>
                            previewMutation.mutate({
                              serverPath: file.path,
                              fileName: file.name,
                            })
                          }
                          className="shrink-0 rounded border px-2 py-0.5 text-[11px] hover:bg-[var(--bg-elevated)]"
                          style={{ borderColor: 'var(--border-subtle)' }}
                        >
                          预览
                        </button>
                      </div>
                    )
                  })}

                  {(serverBrowse?.directories.length ?? 0) === 0 &&
                    serverFiles.length === 0 && (
                      <div
                        className="py-8 text-center text-xs"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        当前目录没有子目录或受支持的歌单文件
                      </div>
                    )}
                </div>
              )}

              {serverFiles.length > 0 && currentServerDir && (
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      if (selectedServerFiles.size === serverFiles.length) {
                        setSelectedServerFiles(new Set())
                      } else {
                        setSelectedServerFiles(
                          new Set(serverFiles.map((f) => f.name)),
                        )
                      }
                    }}
                    className="text-xs underline"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {selectedServerFiles.size === serverFiles.length
                      ? '取消全选'
                      : `全选当前目录 (${serverFiles.length})`}
                  </button>
                  <button
                    type="button"
                    disabled={batchImportMutation.isPending}
                    onClick={() =>
                      batchImportMutation.mutate({
                        dirPath: currentServerDir,
                        fileNames: Array.from(selectedServerFiles),
                      })
                    }
                    className="rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                    style={{
                      background: 'var(--accent-primary)',
                      color: '#fff',
                    }}
                  >
                    {batchImportMutation.isPending
                      ? '批量导入中…'
                      : selectedServerFiles.size > 0
                        ? `批量导入已选 (${selectedServerFiles.size})`
                        : `批量导入本目录全部 (${serverFiles.length})`}
                  </button>
                </div>
              )}
            </div>
          )}

          {/* 服务端目录批量导入结果报告 */}
          {batchResult && (
            <div
              className="space-y-2 rounded-lg border p-3 text-xs"
              style={{
                borderColor: 'var(--border-subtle)',
                background: 'var(--bg-elevated)',
              }}
            >
              <div className="font-semibold">
                批量导入报告：{batchResult.imported_playlists} 个歌单，共{' '}
                {batchResult.imported_songs} 首歌曲
              </div>
              <div className="max-h-44 space-y-1 overflow-y-auto">
                {batchResult.items.map((item) => (
                  <div
                    key={item.file_name}
                    className="flex items-center justify-between gap-2 rounded px-2 py-1"
                    style={{ background: 'var(--bg-surface)' }}
                  >
                    <span className="truncate font-medium">
                      {item.file_name}
                      {item.playlist_name ? ` → ${item.playlist_name}` : ''}
                    </span>
                    <span
                      className="font-mono-num shrink-0 text-[11px]"
                      style={{
                        color: item.error ? '#e5486d' : 'var(--text-secondary)',
                      }}
                    >
                      {item.error
                        ? `失败：${item.error}`
                        : item.skipped
                          ? '已跳过'
                          : `命中 ${item.matched_count}/${item.total_entries}`}
                    </span>
                  </div>
                ))}
              </div>
            </div>
          )}

          {/* 单文件 Dry-Run 匹配预览面板 */}
          {preview && (
            <div
              className="space-y-3 rounded-lg border p-3"
              style={{
                borderColor: 'var(--border-strong)',
                background: 'var(--bg-elevated)',
              }}
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex flex-wrap items-center gap-2 text-xs">
                  <span
                    className="rounded px-1.5 py-0.5 text-[10px] font-semibold uppercase"
                    style={{
                      background: 'var(--accent-soft)',
                      color: 'var(--accent-primary)',
                    }}
                  >
                    {preview.format}
                  </span>
                  <span className="font-medium">
                    总计 {preview.total_entries} 条
                  </span>
                  <span className="inline-flex items-center gap-1 text-emerald-600">
                    <CheckCircle2 className="h-3.5 w-3.5" />
                    命中 {preview.matched_count}
                  </span>
                  {preview.ambiguous_count > 0 && (
                    <span className="inline-flex items-center gap-1 text-amber-600">
                      <AlertTriangle className="h-3.5 w-3.5" />
                      歧义 {preview.ambiguous_count}
                    </span>
                  )}
                  {preview.missing_count > 0 && (
                    <span className="inline-flex items-center gap-1 text-rose-500">
                      <XCircle className="h-3.5 w-3.5" />
                      缺失 {preview.missing_count}
                    </span>
                  )}
                </div>

                <div className="flex items-center gap-1 text-[11px]">
                  {(
                    [
                      ['all', '全部'],
                      ['matched', '命中'],
                      ['ambiguous', '歧义'],
                      ['missing', '缺失'],
                    ] as const
                  ).map(([key, label]) => (
                    <button
                      key={key}
                      type="button"
                      onClick={() => setPreviewFilter(key)}
                      className="rounded px-2 py-0.5"
                      style={{
                        background:
                          previewFilter === key
                            ? 'var(--accent-soft)'
                            : 'transparent',
                        color:
                          previewFilter === key
                            ? 'var(--accent-primary)'
                            : 'var(--text-muted)',
                      }}
                    >
                      {label}
                    </button>
                  ))}
                </div>
              </div>

              <div className="flex items-center gap-2">
                <label
                  htmlFor="import-playlist-name"
                  className="shrink-0 text-xs"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  导入歌单名
                </label>
                <input
                  id="import-playlist-name"
                  value={targetName}
                  onChange={(e) => setTargetName(e.target.value)}
                  className="h-8 flex-1 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </div>

              <div
                className="max-h-52 overflow-y-auto rounded-md border text-[11px]"
                style={{
                  borderColor: 'var(--border-subtle)',
                  background: 'var(--bg-surface)',
                }}
              >
                {filteredEntries.slice(0, 120).map((entry) => (
                  <div
                    key={entry.index}
                    className="flex items-center justify-between gap-2 border-b px-2.5 py-1.5 last:border-b-0"
                    style={{ borderColor: 'var(--border-subtle)' }}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-medium">
                        {entry.matched_title ||
                          entry.raw_title ||
                          entry.raw_path ||
                          `#${entry.index}`}
                      </div>
                      <div
                        className="truncate text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {entry.matched_relative_path || entry.raw_path || '—'}
                      </div>
                    </div>
                    <span
                      className="shrink-0 rounded px-1.5 py-0.5 text-[10px]"
                      style={{
                        background:
                          entry.status === 'matched'
                            ? 'rgba(16, 185, 129, 0.14)'
                            : entry.status === 'ambiguous'
                              ? 'rgba(245, 158, 11, 0.14)'
                              : 'rgba(229, 72, 109, 0.14)',
                        color:
                          entry.status === 'matched'
                            ? '#059669'
                            : entry.status === 'ambiguous'
                              ? '#d97706'
                              : '#e5486d',
                      }}
                    >
                      {entry.status === 'matched'
                        ? `命中 (${entry.match_tier ?? 'ok'})`
                        : entry.status === 'ambiguous'
                          ? `歧义 (${entry.candidates?.length ?? 0})`
                          : '缺失'}
                    </span>
                  </div>
                ))}
                {filteredEntries.length > 120 && (
                  <div
                    className="py-2 text-center text-[10px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    仅展示前 120 条明细（实际导入全部{' '}
                    {preview.matched_song_ids.length} 首已匹配歌曲）
                  </div>
                )}
              </div>

              <div className="flex justify-end gap-2">
                <button
                  type="button"
                  onClick={() => setPreview(null)}
                  className="rounded-md border px-3 py-1.5 text-xs hover:bg-[var(--bg-hover)]"
                  style={{ borderColor: 'var(--border-subtle)' }}
                >
                  清除预览
                </button>
                <button
                  type="button"
                  disabled={
                    !targetName.trim() ||
                    preview.matched_song_ids.length === 0 ||
                    commitMutation.isPending
                  }
                  onClick={() => commitMutation.mutate()}
                  className="rounded-md px-3 py-1.5 text-xs font-medium disabled:opacity-50"
                  style={{
                    background: 'var(--accent-primary)',
                    color: '#fff',
                  }}
                >
                  {commitMutation.isPending
                    ? '写入中…'
                    : `确认导入 (${preview.matched_song_ids.length} 首)`}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  )
}
