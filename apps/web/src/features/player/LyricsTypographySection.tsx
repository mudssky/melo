import {
  Check,
  Download,
  Loader2,
  RotateCcw,
  Search,
  Sparkles,
  Trash2,
  Type,
  Upload,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import {
  type CatalogFontItem,
  type CustomFontRecord,
  deleteCustomFont,
  installCatalogFont,
  listCustomFonts,
  uploadCustomFont,
} from '../../api/client'
import { RangeSlider } from '../../components/MotionPrimitives'
import { formatBytes } from '../../lib/format'
import {
  buildLyricsFontStack,
  detectInstalledSystemFontPresets,
  ensureCustomLyricsFontLoaded,
  enumerateSystemFonts,
  invalidateCustomFontCache,
  SYSTEM_FONT_QUICK_PRESETS,
} from './lyricsFontLoader'
import {
  DEFAULT_LYRICS_FONT,
  DEFAULT_LYRICS_FONT_SIZE,
  DEFAULT_LYRICS_FONT_WEIGHT,
  getLyricsFontDisplayName,
  LYRICS_FONT_SIZE_MAX,
  LYRICS_FONT_SIZE_MIN,
  LYRICS_FONT_WEIGHT_OPTIONS,
  type LyricsFontSelection,
  type LyricsFontWeight,
  usePlayerSkinStore,
} from './playerSkinStore'

type FontSourceTab = 'system' | 'custom' | 'catalog'

const MAX_UPLOAD_FONT_BYTES = 32 * 1024 * 1024
const ALLOWED_FONT_EXT_RE = /\.(woff2|ttf|otf)$/i

function formatByteSize(bytes: number): string {
  return formatBytes(bytes, { kbDecimals: 0 })
}

export interface LyricsTypographySectionProps {
  /** 控件无障碍标签前缀（如「全局」或皮肤名）。 */
  scopeLabel: string
  /** 当前生效字体（全局模式为全局值；单皮肤模式为解析后的生效值）。 */
  font: LyricsFontSelection
  /** 当前生效字重（400 / 500 / 600）。 */
  fontWeight: LyricsFontWeight
  /** 当前生效沉浸页基准字号（14..=24 px）。 */
  fontSize: number
  /** 单皮肤模式下是否单独覆写了字体。 */
  fontOverridden?: boolean
  /** 单皮肤模式下是否单独覆写了字重。 */
  weightOverridden?: boolean
  /** 单皮肤模式下是否单独覆写了基准字号。 */
  sizeOverridden?: boolean
  /** 单皮肤模式下展示「跟随全局」提示。 */
  showInheritanceTag?: boolean
  /** 单皮肤模式下，当前全局默认字体（用于回显跟随信息）。 */
  globalFontFallback?: LyricsFontSelection
  /** 是否允许管理（上传 / 删除 / 下载安装）服务端自定义字体库（默认全局页开启，单皮肤页亦可直接选用或上传）。 */
  allowManageLibrary?: boolean
  onChangeFont: (next: LyricsFontSelection) => void
  onChangeWeight: (next: LyricsFontWeight) => void
  onChangeSize: (next: number) => void
  onResetFont?: () => void
  onResetWeight?: () => void
  onResetSize?: () => void
}

/**
 * 歌词专用字体、字重与基准字号设置区块：
 * - 零包体膨胀：支持「本机系统字体（Tauri `fontdb` / Chromium `queryLocalFonts` / 手动输入）」、
 *   「用户上传自定义字体（存入服务端 `BlobStore`，跨端同步）」与「内置精选 OFL 开源字体按需下载」三大来源；
 * - 一套组件同时服务「全局表现」与「单皮肤专属定制」两处，支持单皮肤按需覆写与单项恢复跟随全局。
 *
 * # 参数
 * - `props`：`LyricsTypographySectionProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export function LyricsTypographySection({
  scopeLabel,
  font,
  fontWeight,
  fontSize,
  fontOverridden = false,
  weightOverridden = false,
  sizeOverridden = false,
  showInheritanceTag = false,
  globalFontFallback,
  allowManageLibrary = true,
  onChangeFont,
  onChangeWeight,
  onChangeSize,
  onResetFont,
  onResetWeight,
  onResetSize,
}: LyricsTypographySectionProps) {
  const clearCustomFontReference = usePlayerSkinStore(
    (s) => s.clearCustomFontReference,
  )

  const [sourceTab, setSourceTab] = useState<FontSourceTab>(() =>
    font.customFontId != null ? 'custom' : 'system',
  )
  const [customFonts, setCustomFonts] = useState<CustomFontRecord[]>([])
  const [catalogFonts, setCatalogFonts] = useState<CatalogFontItem[]>([])
  const [loadingRemote, setLoadingRemote] = useState(false)
  const [uploading, setUploading] = useState(false)
  const [installingKey, setInstallingKey] = useState<string | null>(null)
  const [deletingId, setDeletingId] = useState<number | null>(null)
  const [feedback, setFeedback] = useState<{
    kind: 'info' | 'error'
    text: string
  } | null>(null)

  const [manualFontInput, setManualFontInput] = useState('')
  const [systemFonts, setSystemFonts] = useState<string[] | null>(null)
  const [systemFontsLoading, setSystemFontsLoading] = useState(false)
  const [systemFontQuery, setSystemFontQuery] = useState('')
  const [systemHint, setSystemHint] = useState<string | null>(null)

  const fileInputRef = useRef<HTMLInputElement | null>(null)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true
    return () => {
      mountedRef.current = false
    }
  }, [])

  const refreshServerFonts = useCallback(async () => {
    setLoadingRemote(true)
    try {
      const data = await listCustomFonts()
      if (!mountedRef.current) return
      setCustomFonts(data.fonts)
      setCatalogFonts(data.catalog)
    } catch {
      // 离线或单测未提供后端时保持静默，不影响系统字体与字重/字号调节
    } finally {
      if (mountedRef.current) {
        setLoadingRemote(false)
      }
    }
  }, [])

  useEffect(() => {
    void refreshServerFonts()
  }, [refreshServerFonts])

  const availableSystemPresets = useMemo(
    () =>
      detectInstalledSystemFontPresets(SYSTEM_FONT_QUICK_PRESETS, systemFonts),
    [systemFonts],
  )

  const filteredSystemFonts = useMemo(() => {
    if (!systemFonts) return []
    const q = systemFontQuery.trim().toLowerCase()
    if (!q) return systemFonts.slice(0, 80)
    return systemFonts
      .filter((name) => name.toLowerCase().includes(q))
      .slice(0, 80)
  }, [systemFonts, systemFontQuery])

  const handleLoadSystemFonts = async () => {
    setSystemFontsLoading(true)
    setSystemHint(null)
    try {
      const fonts = await enumerateSystemFonts()
      if (fonts && fonts.length > 0) {
        setSystemFonts(fonts)
        setSystemHint(`已读取本机 ${fonts.length} 款字体`)
      } else {
        setSystemHint(
          '当前环境未授予或暂不支持自动枚举本机字体，可直接点击常用字体或在上方手动输入本机字体名。',
        )
      }
    } finally {
      setSystemFontsLoading(false)
    }
  }

  const handleApplyManualFont = () => {
    const trimmed = manualFontInput.trim()
    if (!trimmed) return
    onChangeFont({
      family: trimmed,
      label: trimmed,
      customFontId: null,
    })
    setManualFontInput('')
    setFeedback({ kind: 'info', text: `已应用系统字体「${trimmed}」` })
  }

  const handleSelectCustomFont = async (record: CustomFontRecord) => {
    onChangeFont({
      family: record.family,
      label: record.name,
      customFontId: record.id,
    })
    const ok = await ensureCustomLyricsFontLoaded(
      record.id,
      record.family,
      document,
    )
    if (!ok) {
      setFeedback({
        kind: 'error',
        text: `字体「${record.name}」字节加载失败，已自动回退到默认字体展示`,
      })
    }
  }

  const handleUploadFile = async (file: File | null) => {
    if (!file) return
    setFeedback(null)
    if (!ALLOWED_FONT_EXT_RE.test(file.name)) {
      setFeedback({
        kind: 'error',
        text: '仅支持上传 .woff2、.ttf 或 .otf 字体文件',
      })
      return
    }
    if (file.size > MAX_UPLOAD_FONT_BYTES) {
      setFeedback({
        kind: 'error',
        text: '字体文件超过 32 MB 上限，建议转换为压缩率更高的 .woff2 后再上传',
      })
      return
    }

    setUploading(true)
    try {
      const record = await uploadCustomFont(file)
      await refreshServerFonts()
      await handleSelectCustomFont(record)
      setSourceTab('custom')
      setFeedback({
        kind: 'info',
        text: `已上传并启用「${record.name}」`,
      })
    } catch (err) {
      setFeedback({
        kind: 'error',
        text: `上传失败：${err instanceof Error ? err.message : String(err)}`,
      })
    } finally {
      setUploading(false)
      if (fileInputRef.current) {
        fileInputRef.current.value = ''
      }
    }
  }

  const handleDeleteCustomFont = async (record: CustomFontRecord) => {
    setDeletingId(record.id)
    setFeedback(null)
    try {
      await deleteCustomFont(record.id)
      invalidateCustomFontCache(record.id)
      clearCustomFontReference(record.id)
      await refreshServerFonts()
      setFeedback({
        kind: 'info',
        text: `已移除自定义字体「${record.name}」`,
      })
    } catch (err) {
      setFeedback({
        kind: 'error',
        text: `删除失败：${err instanceof Error ? err.message : String(err)}`,
      })
    } finally {
      setDeletingId(null)
    }
  }

  const handleInstallCatalogFont = async (item: CatalogFontItem) => {
    // 若已安装，直接选中启用
    if (item.installed_font_id != null) {
      const existing = customFonts.find((f) => f.id === item.installed_font_id)
      if (existing) {
        await handleSelectCustomFont(existing)
        setFeedback({ kind: 'info', text: `已启用「${existing.name}」` })
        return
      }
    }
    setInstallingKey(item.key)
    setFeedback(null)
    try {
      const record = await installCatalogFont(item.key)
      await refreshServerFonts()
      await handleSelectCustomFont(record)
      setFeedback({
        kind: 'info',
        text: `已下载并启用「${record.name}」`,
      })
    } catch (err) {
      setFeedback({
        kind: 'error',
        text: `下载失败（${err instanceof Error ? err.message : String(err)}）；若当前处于离线/内网环境，可切换到「自定义字体」手动上传本地 .woff2/.ttf/.otf 文件。`,
      })
    } finally {
      setInstallingKey(null)
    }
  }

  const previewFontStack = buildLyricsFontStack(font.family)
  const activePreviewWeight = Math.min(700, fontWeight + 100)
  const inactivePreviewWeight = fontWeight === 600 ? 500 : 400
  const currentFontLabel = getLyricsFontDisplayName(font)
  const sourceBadge =
    font.family == null ? '默认' : font.customFontId != null ? '自定义' : '系统'

  const isGlobalCustomTypography =
    !showInheritanceTag &&
    (font.family != null ||
      fontWeight !== DEFAULT_LYRICS_FONT_WEIGHT ||
      fontSize !== DEFAULT_LYRICS_FONT_SIZE)

  return (
    <div className="space-y-3">
      {/* 标题行 */}
      <div className="flex items-center justify-between gap-2">
        <div className="flex items-center gap-1.5">
          <Type
            className="h-3.5 w-3.5"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span
            className="text-xs font-semibold"
            style={{ color: 'var(--text-secondary)' }}
          >
            歌词字体与排版
          </span>
        </div>

        {showInheritanceTag ? (
          fontOverridden && onResetFont ? (
            <button
              type="button"
              onClick={onResetFont}
              className="rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--accent-primary)' }}
            >
              字体恢复跟随全局
            </button>
          ) : (
            <span
              className="text-[10.5px]"
              style={{ color: 'var(--text-muted)' }}
            >
              跟随全局（{getLyricsFontDisplayName(globalFontFallback ?? font)}）
            </span>
          )
        ) : (
          isGlobalCustomTypography && (
            <button
              type="button"
              onClick={() => {
                onChangeFont({ ...DEFAULT_LYRICS_FONT })
                onChangeWeight(DEFAULT_LYRICS_FONT_WEIGHT)
                onChangeSize(DEFAULT_LYRICS_FONT_SIZE)
              }}
              className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10.5px] font-medium transition hover:bg-[var(--bg-hover)]"
              style={{ color: 'var(--accent-primary)' }}
            >
              <RotateCcw className="h-3 w-3" />
              <span>恢复默认</span>
            </button>
          )
        )}
      </div>

      {/* 实时双行歌词预览卡 */}
      <div
        className="rounded-xl border px-3.5 py-2.5"
        style={{
          background: 'var(--bg-elevated)',
          borderColor: fontOverridden
            ? 'var(--accent-primary)'
            : 'var(--border-subtle)',
        }}
      >
        <div className="mb-1.5 flex items-center justify-between gap-2 text-[10.5px]">
          <span
            className="truncate font-medium"
            style={{ color: 'var(--text-secondary)' }}
          >
            当前字体：{currentFontLabel}
          </span>
          <span
            className="shrink-0 rounded-full border px-1.5 py-0.2 text-[9.5px]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-muted)',
              background: 'var(--bg-surface)',
            }}
          >
            {sourceBadge}
          </span>
        </div>
        <div
          className="space-y-0.5 overflow-hidden"
          style={{ fontFamily: previewFontStack }}
        >
          <div
            className="truncate leading-snug"
            style={{
              fontSize: `${Math.min(20, Math.max(13, fontSize - 1))}px`,
              fontWeight: activePreviewWeight,
              color: 'var(--accent-primary)',
            }}
          >
            山海星河皆入耳，此刻风声也温柔
          </div>
          <div
            className="truncate text-[12px] leading-snug"
            style={{
              fontWeight: inactivePreviewWeight,
              color: 'var(--text-muted)',
            }}
          >
            Lyrics Typography · Aa Bb 123
          </div>
        </div>
      </div>

      {/* 字体来源切换 Tabs：系统字体 / 自定义字体 / 精选开源 */}
      <div
        className="rounded-xl border p-2.5"
        style={{
          background: 'var(--bg-elevated)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        <div
          role="tablist"
          aria-label={`${scopeLabel}歌词字体来源`}
          className="mb-2.5 grid grid-cols-3 gap-1 rounded-lg border p-0.5"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          {(
            [
              ['system', '系统字体'],
              [
                'custom',
                customFonts.length > 0
                  ? `自定义 (${customFonts.length})`
                  : '自定义字体',
              ],
              ['catalog', '精选开源'],
            ] as const
          ).map(([tabId, label]) => {
            const active = sourceTab === tabId
            return (
              <button
                key={tabId}
                type="button"
                role="tab"
                aria-selected={active}
                onClick={() => setSourceTab(tabId)}
                className="h-7 rounded-md text-[11px] font-medium transition"
                style={{
                  background: active ? 'var(--accent-soft)' : 'transparent',
                  color: active
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
                }}
              >
                {label}
              </button>
            )
          })}
        </div>

        {/* 来源 1：本机系统字体 */}
        {sourceTab === 'system' && (
          <div className="space-y-2.5">
            <div className="flex flex-wrap gap-1.5">
              <button
                type="button"
                onClick={() => onChangeFont({ ...DEFAULT_LYRICS_FONT })}
                className="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] transition"
                style={{
                  borderColor:
                    font.family == null
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                  background:
                    font.family == null
                      ? 'var(--accent-soft)'
                      : 'var(--bg-surface)',
                  color:
                    font.family == null
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                }}
              >
                {font.family == null && <Check className="h-3 w-3" />}
                <span>跟随界面默认</span>
              </button>
              {availableSystemPresets.map((preset) => {
                const selected =
                  font.customFontId == null && font.family === preset.family
                return (
                  <button
                    key={preset.family}
                    type="button"
                    title={preset.hint}
                    onClick={() =>
                      onChangeFont({
                        family: preset.family,
                        label: preset.label,
                        customFontId: null,
                      })
                    }
                    className="inline-flex items-center gap-1 rounded-lg border px-2 py-1 text-[11px] transition"
                    style={{
                      fontFamily: buildLyricsFontStack(preset.family),
                      borderColor: selected
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                      background: selected
                        ? 'var(--accent-soft)'
                        : 'var(--bg-surface)',
                      color: selected
                        ? 'var(--accent-primary)'
                        : 'var(--text-primary)',
                    }}
                  >
                    {selected && <Check className="h-3 w-3 shrink-0" />}
                    <span>{preset.label}</span>
                  </button>
                )
              })}
            </div>

            {availableSystemPresets.length === 0 && (
              <div
                className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2 text-[10.5px]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                <span>未检测到额外已装中文风格字体，可去精选开源一键下载</span>
                <button
                  type="button"
                  onClick={() => setSourceTab('catalog')}
                  className="shrink-0 font-medium hover:underline"
                  style={{ color: 'var(--accent-primary)' }}
                >
                  去看看
                </button>
              </div>
            )}

            {/* 手动输入任意字体名（跨浏览器兜底） */}
            <div className="flex items-center gap-1.5">
              <input
                type="text"
                value={manualFontInput}
                onChange={(e) => setManualFontInput(e.target.value)}
                onKeyDown={(e) => {
                  if (e.key === 'Enter') {
                    e.preventDefault()
                    handleApplyManualFont()
                  }
                }}
                placeholder="手动输入本机字体名，如 LXGW WenKai"
                aria-label={`${scopeLabel}手动输入歌词字体名`}
                className="h-7 min-w-0 flex-1 rounded-lg border px-2.5 text-[11px] outline-none focus:border-[var(--accent-primary)]"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              />
              <button
                type="button"
                disabled={!manualFontInput.trim()}
                onClick={handleApplyManualFont}
                className="h-7 shrink-0 rounded-lg border px-2.5 text-[11px] font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-45"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                应用
              </button>
            </div>

            {/* 读取本机已安装字体 */}
            <div className="space-y-2">
              <button
                type="button"
                disabled={systemFontsLoading}
                onClick={() => void handleLoadSystemFonts()}
                className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border py-1.5 text-[11px] font-medium transition hover:bg-[var(--bg-hover)] disabled:opacity-60"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                {systemFontsLoading ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <Search className="h-3.5 w-3.5" />
                )}
                <span>
                  {systemFonts
                    ? '重新读取本机已安装字体'
                    : '读取本机已安装字体'}
                </span>
              </button>

              {systemHint && (
                <p
                  className="text-[10.5px] leading-relaxed"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {systemHint}
                </p>
              )}

              {systemFonts && systemFonts.length > 0 && (
                <div className="space-y-1.5">
                  <input
                    type="search"
                    value={systemFontQuery}
                    onChange={(e) => setSystemFontQuery(e.target.value)}
                    placeholder="搜索已读取的本机字体…"
                    aria-label="搜索本机字体"
                    className="h-7 w-full rounded-lg border px-2.5 text-[11px] outline-none focus:border-[var(--accent-primary)]"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-primary)',
                    }}
                  />
                  <div
                    className="max-h-36 space-y-1 overflow-y-auto rounded-lg border p-1"
                    style={{
                      background: 'var(--bg-surface)',
                      borderColor: 'var(--border-subtle)',
                    }}
                  >
                    {filteredSystemFonts.length === 0 ? (
                      <div
                        className="py-3 text-center text-[11px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        未找到匹配的系统字体
                      </div>
                    ) : (
                      filteredSystemFonts.map((family) => {
                        const selected =
                          font.customFontId == null && font.family === family
                        return (
                          <button
                            key={family}
                            type="button"
                            onClick={() =>
                              onChangeFont({
                                family,
                                label: family,
                                customFontId: null,
                              })
                            }
                            className="flex w-full items-center justify-between rounded-md px-2 py-1 text-left text-[11.5px] transition hover:bg-[var(--bg-hover)]"
                            style={{
                              fontFamily: buildLyricsFontStack(family),
                              background: selected
                                ? 'var(--accent-soft)'
                                : undefined,
                              color: selected
                                ? 'var(--accent-primary)'
                                : 'var(--text-primary)',
                            }}
                          >
                            <span className="truncate">{family}</span>
                            {selected && <Check className="h-3 w-3 shrink-0" />}
                          </button>
                        )
                      })
                    )}
                  </div>
                </div>
              )}
            </div>
          </div>
        )}

        {/* 来源 2：用户上传自定义字体（服务端 BlobStore 持久化 + 跨端同步） */}
        {sourceTab === 'custom' && (
          <div className="space-y-2.5">
            {allowManageLibrary && (
              <div>
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".woff2,.ttf,.otf"
                  className="hidden"
                  onChange={(e) =>
                    void handleUploadFile(e.target.files?.[0] ?? null)
                  }
                />
                <button
                  type="button"
                  disabled={uploading}
                  onClick={() => fileInputRef.current?.click()}
                  className="inline-flex w-full items-center justify-center gap-1.5 rounded-lg border border-dashed py-2 text-[11.5px] font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-60"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-strong)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  {uploading ? (
                    <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  ) : (
                    <Upload className="h-3.5 w-3.5" />
                  )}
                  <span>
                    {uploading
                      ? '正在校验并上传字体…'
                      : '上传字体文件（.woff2 / .ttf / .otf，≤32 MB）'}
                  </span>
                </button>
              </div>
            )}

            {loadingRemote && customFonts.length === 0 ? (
              <div
                className="flex items-center justify-center gap-1.5 py-4 text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
                <span>加载字体库…</span>
              </div>
            ) : customFonts.length === 0 ? (
              <div
                className="rounded-lg border px-3 py-3 text-center text-[11px] leading-relaxed"
                style={{
                  background: 'var(--bg-surface)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-muted)',
                }}
              >
                还没有已上传的自定义字体。上传后将保存在服务端，你的 Web
                与桌面端都能自动同步使用。
              </div>
            ) : (
              <div className="max-h-44 space-y-1.5 overflow-y-auto">
                {customFonts.map((record) => {
                  const selected = font.customFontId === record.id
                  const deleting = deletingId === record.id
                  return (
                    <div
                      key={record.id}
                      className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-1.5 transition"
                      style={{
                        background: selected
                          ? 'var(--accent-soft)'
                          : 'var(--bg-surface)',
                        borderColor: selected
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                      }}
                    >
                      <button
                        type="button"
                        onClick={() => void handleSelectCustomFont(record)}
                        className="flex min-w-0 flex-1 items-center justify-between gap-2 text-left"
                      >
                        <div className="min-w-0">
                          <div
                            className="truncate text-[11.5px] font-medium"
                            style={{
                              color: selected
                                ? 'var(--accent-primary)'
                                : 'var(--text-primary)',
                            }}
                          >
                            {record.name}
                          </div>
                          <div
                            className="mt-0.5 flex items-center gap-1.5 text-[10px]"
                            style={{ color: 'var(--text-muted)' }}
                          >
                            <span className="uppercase">{record.format}</span>
                            <span>·</span>
                            <span className="font-mono-num">
                              {formatByteSize(record.size_bytes)}
                            </span>
                            {record.source === 'catalog' && (
                              <>
                                <span>·</span>
                                <span>开源目录</span>
                              </>
                            )}
                          </div>
                        </div>
                        {selected && (
                          <Check
                            className="h-3.5 w-3.5 shrink-0"
                            style={{ color: 'var(--accent-primary)' }}
                          />
                        )}
                      </button>

                      {allowManageLibrary && (
                        <button
                          type="button"
                          disabled={deleting}
                          onClick={() => void handleDeleteCustomFont(record)}
                          title={`删除字体「${record.name}」`}
                          aria-label={`删除字体 ${record.name}`}
                          className="rounded p-1 transition hover:bg-red-500/10 hover:text-red-500 disabled:opacity-40"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {deleting ? (
                            <Loader2 className="h-3.5 w-3.5 animate-spin" />
                          ) : (
                            <Trash2 className="h-3.5 w-3.5" />
                          )}
                        </button>
                      )}
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}

        {/* 来源 3：精选 OFL 开源字体按需下载目录 */}
        {sourceTab === 'catalog' && (
          <div className="space-y-2">
            <div
              className="flex items-start gap-1.5 rounded-lg border px-2.5 py-2 text-[10.5px] leading-relaxed"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-muted)',
              }}
            >
              <Sparkles
                className="mt-0.5 h-3 w-3 shrink-0"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>
                精选 SIL OFL
                开源字体，按需由服务端下载并缓存到字体库，不增加客户端安装包体积。
              </span>
            </div>

            {catalogFonts.length === 0 ? (
              <div
                className="py-3 text-center text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                {loadingRemote ? '正在加载开源字体目录…' : '暂无可用开源目录项'}
              </div>
            ) : (
              <div className="space-y-1.5">
                {catalogFonts.map((item) => {
                  const installed = item.installed_font_id != null
                  const selected =
                    installed && font.customFontId === item.installed_font_id
                  const busy = installingKey === item.key
                  return (
                    <div
                      key={item.key}
                      className="flex items-center justify-between gap-2 rounded-lg border px-2.5 py-2"
                      style={{
                        background: selected
                          ? 'var(--accent-soft)'
                          : 'var(--bg-surface)',
                        borderColor: selected
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                      }}
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center gap-1.5">
                          <span
                            className="truncate text-[11.5px] font-semibold"
                            style={{
                              color: selected
                                ? 'var(--accent-primary)'
                                : 'var(--text-primary)',
                            }}
                          >
                            {item.name}
                          </span>
                          <span
                            className="shrink-0 rounded border px-1 py-0.2 text-[9px]"
                            style={{
                              borderColor: 'var(--border-subtle)',
                              color: 'var(--text-muted)',
                            }}
                          >
                            {item.license} · {item.approx_size}
                          </span>
                        </div>
                        <p
                          className="mt-0.5 line-clamp-2 text-[10px] leading-relaxed"
                          style={{ color: 'var(--text-muted)' }}
                        >
                          {item.description}
                        </p>
                      </div>

                      <button
                        type="button"
                        disabled={busy}
                        onClick={() => void handleInstallCatalogFont(item)}
                        className="inline-flex shrink-0 items-center gap-1 rounded-lg border px-2 py-1 text-[10.5px] font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)] disabled:opacity-55"
                        style={{
                          background: selected
                            ? 'var(--bg-surface)'
                            : 'var(--bg-elevated)',
                          borderColor: selected
                            ? 'var(--accent-primary)'
                            : 'var(--border-subtle)',
                          color: selected
                            ? 'var(--accent-primary)'
                            : 'var(--text-secondary)',
                        }}
                      >
                        {busy ? (
                          <Loader2 className="h-3 w-3 animate-spin" />
                        ) : selected ? (
                          <Check className="h-3 w-3" />
                        ) : (
                          <Download className="h-3 w-3" />
                        )}
                        <span>
                          {busy
                            ? '下载中'
                            : selected
                              ? '使用中'
                              : installed
                                ? '启用'
                                : '下载'}
                        </span>
                      </button>
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}

        {feedback && (
          <div
            role="status"
            className="mt-2 rounded-lg border px-2.5 py-1.5 text-[10.5px] leading-relaxed"
            style={{
              background:
                feedback.kind === 'error'
                  ? 'rgba(239, 68, 68, 0.08)'
                  : 'var(--bg-surface)',
              borderColor:
                feedback.kind === 'error'
                  ? 'rgba(239, 68, 68, 0.32)'
                  : 'var(--border-subtle)',
              color:
                feedback.kind === 'error' ? '#ef4444' : 'var(--text-secondary)',
            }}
          >
            {feedback.text}
          </div>
        )}
      </div>

      {/* 字重与基准字号微调 */}
      <div
        className="space-y-3 rounded-xl border p-3"
        style={{
          background: 'var(--bg-elevated)',
          borderColor: 'var(--border-subtle)',
        }}
      >
        {/* 歌词字重 */}
        <div>
          <div className="mb-1.5 flex items-center justify-between gap-2 text-[11px]">
            <span style={{ color: 'var(--text-secondary)' }}>歌词字重</span>
            <div className="flex items-center gap-2">
              {showInheritanceTag && !weightOverridden && (
                <span style={{ color: 'var(--text-muted)' }}>跟随全局</span>
              )}
              {weightOverridden && onResetWeight && (
                <button
                  type="button"
                  onClick={onResetWeight}
                  className="rounded px-1 py-0.5 text-[10px] font-medium transition hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--accent-primary)' }}
                >
                  恢复跟随全局
                </button>
              )}
            </div>
          </div>
          <div className="grid grid-cols-3 gap-1.5">
            {LYRICS_FONT_WEIGHT_OPTIONS.map((opt) => {
              const active = fontWeight === opt.value
              return (
                <button
                  key={opt.value}
                  type="button"
                  aria-pressed={active}
                  onClick={() => onChangeWeight(opt.value)}
                  className="rounded-lg border py-1.5 text-[11px] transition"
                  style={{
                    fontWeight: opt.value,
                    borderColor: active
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    borderStyle:
                      showInheritanceTag && !weightOverridden && active
                        ? 'dashed'
                        : 'solid',
                    background: active
                      ? 'var(--accent-soft)'
                      : 'var(--bg-surface)',
                    color: active
                      ? 'var(--accent-primary)'
                      : 'var(--text-secondary)',
                  }}
                >
                  {opt.label}
                </button>
              )
            })}
          </div>
        </div>

        {/* 沉浸页基准字号 */}
        <div>
          <div className="mb-1 flex items-center justify-between gap-2 text-[11px]">
            <span style={{ color: 'var(--text-secondary)' }}>
              沉浸页歌词字号
            </span>
            <div className="flex items-center gap-2">
              <span
                className="font-mono-num"
                style={{ color: 'var(--text-muted)' }}
              >
                {fontSize} px
                {showInheritanceTag && !sizeOverridden ? ' · 全局' : ''}
              </span>
              {sizeOverridden && onResetSize && (
                <button
                  type="button"
                  onClick={onResetSize}
                  className="rounded px-1 py-0.5 text-[10px] font-medium transition hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--accent-primary)' }}
                >
                  恢复跟随全局
                </button>
              )}
            </div>
          </div>
          <div
            className="flex items-center gap-2.5 rounded-lg border px-2.5 py-1.5"
            style={{
              background: 'var(--bg-surface)',
              borderColor: sizeOverridden
                ? 'var(--accent-primary)'
                : 'var(--border-subtle)',
            }}
          >
            <span
              className="shrink-0 text-[10px]"
              style={{ color: 'var(--text-muted)' }}
            >
              紧凑
            </span>
            <RangeSlider
              value={fontSize}
              min={LYRICS_FONT_SIZE_MIN}
              max={LYRICS_FONT_SIZE_MAX}
              step={1}
              onChange={onChangeSize}
              formatTooltip={(v) => `${v} px`}
              ariaLabel={`${scopeLabel}歌词基准字号`}
              className="flex-1"
            />
            <span
              className="shrink-0 text-[10px]"
              style={{ color: 'var(--text-muted)' }}
            >
              大字
            </span>
          </div>
        </div>
      </div>
    </div>
  )
}
