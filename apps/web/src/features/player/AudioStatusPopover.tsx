import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  ArrowRight,
  Gauge,
  Globe,
  HardDrive,
  Loader2,
  Pin,
  PinOff,
  Radio,
  RotateCcw,
  Speaker,
  X,
} from 'lucide-react'
import {
  type AudioEngineStatus,
  createApiClient,
  detectPreferredStreamFormat,
  fetchSystemStreamCapabilities,
  formatStreamQualityLabel,
  isTauriDesktop,
  probeSongStreamSignal,
  STREAM_QUALITY_OPTIONS,
  type StreamFormat,
  type StreamQuality,
  unwrapApiData,
} from '../../api/client'
import { PopoverShell } from '../../components/MotionPrimitives'
import {
  cacheDesktopOfflineTrack,
  listDesktopOfflineTracks,
  setDesktopOfflinePinned,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { usePlayerStore } from './playerStore'

function formatDeliveryLabel(
  mode: string | null,
  format: string | null,
  quality: string | null,
): string {
  const fmt =
    format === 'opus' || format === 'mp3' || format === 'm4a'
      ? (format as StreamFormat)
      : undefined
  const q =
    quality === 'original' ||
    quality === 'high' ||
    quality === 'balanced' ||
    quality === 'saver'
      ? (quality as StreamQuality)
      : 'original'
  switch (mode) {
    case 'original':
      return '原始文件无损直出'
    case 'passthrough':
      return '智能直通（原文件未二次转码）'
    case 'transcoded-cache':
      return `${formatStreamQualityLabel(q, fmt).codecBitrate}（磁盘缓存命中）`
    case 'transcoded-live':
    case 'transcoded':
      return `${formatStreamQualityLabel(q, fmt).codecBitrate}（实时流式转码）`
    case 'fallback-original':
      return '原文件直出（服务端未启用 ffmpeg）'
    default:
      return formatStreamQualityLabel(q, fmt).codecBitrate
  }
}

export interface AudioPopoverAnchor {
  centerX: number
  top: number
}

interface AudioStatusPopoverProps {
  open: boolean
  audioStatus?: AudioEngineStatus
  placement?: 'bottom' | 'immersive'
  anchor?: AudioPopoverAnchor | null
  onClose: () => void
  onToggleExclusive: () => void
  onOpenSettings: () => void
  onNotify: (msg: string) => void
}

/**
 * 底部播放栏与沉浸播放页共用的轻量「音质与出声通道浮窗」：
 * 基于触发按钮坐标向上弹出并带精准指向按钮中央的底边尖角，展示出声通道（浏览器 / Daemon）、
 * 四档流媒体音质与码率说明、实时信号链路，并保留入口前往完整音频设置。
 *
 * # 参数
 * - `open`：是否展示浮层
 * - `audioStatus`：纯 Rust 音频引擎状态
 * - `placement`：无锚点坐标时的默认兜底锚点位置（主底栏或沉浸页底栏上方）
 * - `anchor`：触发按钮在视口中的水平中心与顶边坐标（用于精准居中与底部尖角指向）
 * - `onClose`：关闭回调
 * - `onToggleExclusive`：切换 Daemon 独占模式回调
 * - `onOpenSettings`：显式跳转音频设置页回调
 * - `onNotify`：操作提示回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function AudioStatusPopover({
  open,
  audioStatus,
  placement = 'bottom',
  anchor = null,
  onClose,
  onToggleExclusive,
  onOpenSettings,
  onNotify,
}: AudioStatusPopoverProps) {
  const queryClient = useQueryClient()
  const isDesktop = isTauriDesktop()
  const connectionMode = useDesktopOfflineStore((s) => s.connectionMode)
  const activeProfileId = useDesktopOfflineStore((s) => s.activeProfileId)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const setOutputTarget = usePlayerStore((s) => s.setOutputTarget)
  const nativePlayingFromCache = usePlayerStore((s) => s.nativePlayingFromCache)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const setStreamQuality = usePlayerStore((s) => s.setStreamQuality)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null
  const preferredFormat = detectPreferredStreamFormat()
  const showStreamQualitySection =
    outputTarget === 'browser' ||
    (outputTarget === 'desktop-native' && connectionMode === 'remote')
  const effectiveStreamFormat: StreamFormat =
    outputTarget === 'desktop-native' ? 'mp3' : preferredFormat
  const nativeSpecText = (() => {
    const spec = audioStatus?.source_spec
    if (!spec) return null
    const parts: string[] = []
    if (spec.codec) parts.push(spec.codec.toUpperCase())
    if (spec.bit_depth) parts.push(`${spec.bit_depth}-bit`)
    if (spec.sample_rate) {
      parts.push(`${(spec.sample_rate / 1000).toFixed(1)} kHz`)
    }
    return parts.length > 0 ? parts.join(' · ') : null
  })()

  const { data: offlineTracks = [] } = useQuery({
    queryKey: ['desktop-offline-tracks', activeProfileId],
    queryFn: () =>
      activeProfileId ? listDesktopOfflineTracks(activeProfileId) : [],
    enabled:
      open &&
      isDesktop &&
      connectionMode === 'remote' &&
      Boolean(activeProfileId),
  })

  const currentCachedEntry =
    currentTrack != null
      ? (offlineTracks.find((item) => item.song_id === currentTrack.id) ?? null)
      : null

  const pinTrackMutation = useMutation({
    mutationFn: async () => {
      if (!activeProfileId || !currentTrack) return null
      if (currentCachedEntry) {
        return await setDesktopOfflinePinned(
          activeProfileId,
          currentCachedEntry.cache_key,
          !currentCachedEntry.pinned,
        )
      }
      return await cacheDesktopOfflineTrack({
        profile_id: activeProfileId,
        song_id: currentTrack.id,
        audio_hash: currentTrack.audioHash ?? null,
        title: currentTrack.title,
        artist: currentTrack.artist,
        album: currentTrack.album ?? null,
        duration_seconds: currentTrack.durationSeconds ?? null,
        source_format: currentTrack.sourceFormat ?? null,
        pinned: true,
      })
    },
    onSuccess: (updated) => {
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-tracks', activeProfileId],
      })
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-summary', activeProfileId],
      })
      if (updated) {
        onNotify(
          updated.pinned
            ? `✓ 已固定离线（防自动淘汰）：${updated.title}`
            : `已取消固定离线（转入 Auto LRU）：${updated.title}`,
        )
      }
    },
    onError: (err) => {
      onNotify(
        `离线缓存操作失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const { data: streamCaps } = useQuery({
    queryKey: ['system-stream-capabilities'],
    queryFn: fetchSystemStreamCapabilities,
    staleTime: 60_000,
    enabled: open,
  })

  const { data: songDetail } = useQuery({
    queryKey: ['song-detail', currentTrack?.id],
    enabled: open && currentTrack != null,
    queryFn: async () => {
      if (!currentTrack) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}', {
        params: { path: { id: currentTrack.id } },
      })
      return unwrapApiData(resp)
    },
  })

  const { data: signalProbe } = useQuery({
    queryKey: [
      'song-stream-signal',
      currentTrack?.id,
      streamQuality,
      preferredFormat,
    ],
    enabled: open && outputTarget === 'browser' && currentTrack != null,
    staleTime: 10_000,
    queryFn: async () => {
      if (!currentTrack) return null
      return probeSongStreamSignal(
        currentTrack.id,
        streamQuality,
        preferredFormat,
      )
    },
  })

  const sourceSpecText = (() => {
    if (!songDetail) return null
    const parts: string[] = []
    if (songDetail.format) parts.push(songDetail.format.toUpperCase())
    if (songDetail.bitrate) parts.push(`${songDetail.bitrate} kbps`)
    if (songDetail.sample_rate) {
      parts.push(`${(songDetail.sample_rate / 1000).toFixed(1)} kHz`)
    }
    return parts.length > 0 ? parts.join(' · ') : null
  })()

  const viewportW = typeof window !== 'undefined' ? window.innerWidth : 1280
  const viewportH = typeof window !== 'undefined' ? window.innerHeight : 800
  const edgeMargin = 12
  const popoverWidth = Math.min(352, Math.max(280, viewportW - edgeMargin * 2))
  const popoverLeft = anchor
    ? Math.max(
        edgeMargin,
        Math.min(
          viewportW - popoverWidth - edgeMargin,
          anchor.centerX - popoverWidth / 2,
        ),
      )
    : viewportW - popoverWidth - (placement === 'immersive' ? 24 : 16)
  const popoverBottom = anchor
    ? Math.max(16, viewportH - anchor.top + 12)
    : placement === 'immersive'
      ? 92
      : 86
  const arrowLeft = anchor
    ? Math.max(18, Math.min(popoverWidth - 18, anchor.centerX - popoverLeft))
    : popoverWidth - 42

  return (
    <PopoverShell
      open={open}
      onClose={onClose}
      ariaLabel="音频与流状态"
      origin="bottom-center"
      className="fixed"
      style={{
        left: `${popoverLeft}px`,
        bottom: `${popoverBottom}px`,
        width: `${popoverWidth}px`,
      }}
    >
      {/* 底部尖角：精准指向触发音质/通道按钮的中心 */}
      <span
        aria-hidden="true"
        className="pointer-events-none absolute -bottom-[6px] h-3 w-3 -translate-x-1/2 rotate-45 border-r border-b"
        style={{
          left: `${arrowLeft}px`,
          background: 'var(--bg-surface)',
          borderColor: 'var(--border-strong)',
        }}
      />
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-1.5 font-semibold">
          <Radio
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>
            {showStreamQualitySection ? '音频与流式输出' : '音频输出状态'}
          </span>
        </div>
        <button
          type="button"
          onClick={onClose}
          className="rounded p-1 hover:bg-[var(--bg-hover)]"
          aria-label="关闭音频状态浮层"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 出声通道区：桌面端默认收口为本机原生引擎（仅非常规通道时显示恢复入口）；Web 端保留常规双通道切换 */}
      {isDesktop ? (
        outputTarget !== 'desktop-native' && (
          <div
            className="mb-3 flex items-center justify-between gap-2 rounded-md border px-2.5 py-2 text-[11px]"
            style={{
              background: 'rgba(245, 158, 11, 0.1)',
              borderColor: 'rgba(245, 158, 11, 0.4)',
              color: 'var(--text-primary)',
            }}
          >
            <span className="truncate font-medium">
              高级通道：
              {outputTarget === 'browser' ? '浏览器音频' : '远端主机扬声器'}
            </span>
            <button
              type="button"
              onClick={() => {
                setOutputTarget('desktop-native')
                onNotify('✓ 已恢复本机原生引擎播放')
              }}
              className="melo-pressable inline-flex shrink-0 items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-medium"
              style={{
                background: 'var(--accent-soft)',
                borderColor: 'var(--accent-primary)',
                color: 'var(--accent-primary)',
              }}
            >
              <RotateCcw className="h-3 w-3" />
              <span>恢复本机原生播放</span>
            </button>
          </div>
        )
      ) : (
        <div className="mb-3">
          <div
            className="mb-1.5 text-[11px] font-medium"
            style={{ color: 'var(--text-secondary)' }}
          >
            出声通道
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            <button
              type="button"
              onClick={() => {
                setOutputTarget('browser')
                onNotify('✓ 已切换为浏览器本地出声')
              }}
              className="melo-pressable flex items-center justify-center gap-1.5 rounded-md border py-1.5 text-xs font-medium"
              style={{
                background:
                  outputTarget === 'browser'
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                borderColor:
                  outputTarget === 'browser'
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                color:
                  outputTarget === 'browser'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Globe className="h-3.5 w-3.5" />
              <span>浏览器播放</span>
            </button>
            <button
              type="button"
              onClick={() => {
                setOutputTarget('remote-daemon')
                onNotify('✓ 已切换为远端主机扬声器（遥控）')
              }}
              className="melo-pressable flex items-center justify-center gap-1.5 rounded-md border py-1.5 text-xs font-medium"
              style={{
                background:
                  outputTarget === 'remote-daemon'
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                borderColor:
                  outputTarget === 'remote-daemon'
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                color:
                  outputTarget === 'remote-daemon'
                    ? 'var(--accent-primary)'
                    : 'var(--text-secondary)',
              }}
            >
              <Speaker className="h-3.5 w-3.5" />
              <span>远端主机扬声器</span>
            </button>
          </div>
        </div>
      )}

      {/* 原生引擎或远端主机的声卡与独占直出摘要 */}
      {(outputTarget === 'desktop-native' ||
        outputTarget === 'remote-daemon') && (
        <div
          className="mb-3 space-y-1.5 rounded-md border p-2.5 text-xs"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center justify-between gap-2">
            <span style={{ color: 'var(--text-secondary)' }}>
              {outputTarget === 'desktop-native'
                ? '本机原生引擎独占直出'
                : '远端主机独占直出'}
            </span>
            <button
              type="button"
              onClick={onToggleExclusive}
              className="melo-pressable rounded border px-2 py-0.5 text-[11px] font-medium"
              style={{
                borderColor: audioStatus?.exclusive_mode
                  ? 'var(--signal-exclusive)'
                  : 'var(--border-strong)',
                color: audioStatus?.exclusive_mode
                  ? 'var(--signal-exclusive)'
                  : 'var(--text-primary)',
              }}
            >
              {audioStatus?.exclusive_mode ? '独占已开启' : '当前共享模式'}
            </button>
          </div>
          <div
            className="flex items-center justify-between gap-2 text-[11px]"
            style={{ color: 'var(--text-secondary)' }}
          >
            <span
              className="shrink-0 whitespace-nowrap"
              style={{ color: 'var(--text-muted)' }}
            >
              输出设备
            </span>
            <span
              className="font-mono-num truncate"
              title={
                audioStatus?.active_device ??
                audioStatus?.configured_device ??
                '系统默认设备'
              }
            >
              {audioStatus?.active_device ??
                audioStatus?.configured_device ??
                '系统默认设备'}
            </span>
          </div>
          {(nativeSpecText || audioStatus?.output_sample_rate) && (
            <div
              className="flex items-center justify-between gap-2 text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              <span
                className="shrink-0 whitespace-nowrap"
                style={{ color: 'var(--text-muted)' }}
              >
                输出规格
              </span>
              {(() => {
                const fullSpec = [
                  nativeSpecText,
                  audioStatus?.output_sample_rate
                    ? `${(audioStatus.output_sample_rate / 1000).toFixed(1)} kHz${audioStatus.resampled ? ' 重采样' : ' 直出'}`
                    : null,
                ]
                  .filter(Boolean)
                  .join(' → ')
                return (
                  <span
                    className="font-mono-num truncate"
                    style={{ color: 'var(--signal-exclusive)' }}
                    title={fullSpec}
                  >
                    {fullSpec}
                  </span>
                )
              })()}
            </div>
          )}
        </div>
      )}

      {/* 流媒体音质档位（浏览器播放与桌面远端拉流支持按网络/存储场景调节；本机模式读本地盘隐藏） */}
      {showStreamQualitySection && (
        <div className="mb-3">
          <div className="mb-1.5 flex items-center justify-between text-[11px]">
            <span
              className="flex items-center gap-1 font-medium"
              style={{ color: 'var(--text-secondary)' }}
            >
              <Gauge className="h-3.5 w-3.5" />
              {outputTarget === 'desktop-native' && connectionMode === 'remote'
                ? '远端拉流音质'
                : '流媒体音质'}
            </span>
            {streamCaps && (
              <span
                className="font-mono-num text-[10.5px]"
                style={{
                  color: streamCaps.transcode_available
                    ? 'var(--signal-exclusive)'
                    : '#d97706',
                }}
              >
                {streamCaps.transcode_available
                  ? `${effectiveStreamFormat.toUpperCase()} 流式就绪`
                  : '无 ffmpeg · 原音直出'}
              </span>
            )}
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            {STREAM_QUALITY_OPTIONS.map((opt) => {
              const active = streamQuality === opt.value
              const resolved = formatStreamQualityLabel(
                opt.value,
                effectiveStreamFormat,
              )
              return (
                <button
                  key={opt.value}
                  type="button"
                  onClick={() => {
                    setStreamQuality(opt.value)
                    onNotify(`✓ 已切换流媒体音质：${resolved.compact}`)
                  }}
                  className="melo-pressable rounded-md border px-2.5 py-1.5 text-left"
                  style={{
                    background: active
                      ? 'var(--accent-soft)'
                      : 'var(--bg-elevated)',
                    borderColor: active
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                  }}
                >
                  <div
                    className="text-xs font-medium"
                    style={{
                      color: active
                        ? 'var(--accent-primary)'
                        : 'var(--text-primary)',
                    }}
                  >
                    {resolved.short}
                  </div>
                  <div
                    className="font-mono-num text-[10px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    {resolved.codecBitrate}
                  </div>
                </button>
              )
            })}
          </div>

          {outputTarget === 'browser' &&
            currentTrack &&
            (sourceSpecText || signalProbe) && (
              <div
                className="mt-2.5 space-y-1 rounded-md border p-2 text-[11px]"
                style={{
                  background: 'var(--bg-elevated)',
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <div className="flex items-center gap-1 font-medium">
                  <Activity
                    className="h-3 w-3"
                    style={{ color: 'var(--signal-exclusive)' }}
                  />
                  <span className="truncate">当前信号链路</span>
                </div>
                {sourceSpecText && (
                  <div className="flex items-center justify-between gap-2">
                    <span style={{ color: 'var(--text-muted)' }}>源文件</span>
                    <span className="font-mono-num truncate">
                      {sourceSpecText}
                    </span>
                  </div>
                )}
                {signalProbe && (
                  <div className="flex items-center justify-between gap-2">
                    <span style={{ color: 'var(--text-muted)' }}>实际交付</span>
                    <span
                      className="font-mono-num truncate"
                      style={{ color: 'var(--signal-exclusive)' }}
                    >
                      {formatDeliveryLabel(
                        signalProbe.mode,
                        signalProbe.format,
                        signalProbe.quality,
                      )}
                    </span>
                  </div>
                )}
              </div>
            )}
        </div>
      )}

      {/* 远端模式当前曲目离线缓存状态与一键固定离线（Pin） */}
      {isDesktop &&
        connectionMode === 'remote' &&
        activeProfileId &&
        currentTrack && (
          <div
            className="mb-3 rounded-md border p-2.5 text-xs"
            style={{
              background: 'var(--bg-elevated)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center justify-between gap-2">
              <div className="flex min-w-0 items-center gap-1.5">
                <HardDrive
                  className="h-3.5 w-3.5 shrink-0"
                  style={{
                    color:
                      nativePlayingFromCache || currentCachedEntry
                        ? 'var(--signal-exclusive)'
                        : 'var(--text-muted)',
                  }}
                />
                <span className="truncate font-medium">
                  {nativePlayingFromCache
                    ? '离线缓存命中播放'
                    : currentCachedEntry?.pinned
                      ? '已固定离线（Pinned）'
                      : currentCachedEntry
                        ? '已自动缓存（Auto LRU）'
                        : '在线流媒体（未缓存）'}
                </span>
              </div>
              <button
                type="button"
                disabled={pinTrackMutation.isPending}
                onClick={() => pinTrackMutation.mutate()}
                className="melo-pressable inline-flex shrink-0 items-center gap-1 rounded border px-2 py-0.5 text-[11px] font-medium disabled:opacity-50"
                style={{
                  borderColor: currentCachedEntry?.pinned
                    ? 'var(--accent-primary)'
                    : 'var(--border-strong)',
                  background: currentCachedEntry?.pinned
                    ? 'var(--accent-soft)'
                    : 'var(--bg-surface)',
                  color: currentCachedEntry?.pinned
                    ? 'var(--accent-primary)'
                    : 'var(--text-primary)',
                }}
              >
                {pinTrackMutation.isPending ? (
                  <Loader2 className="h-3 w-3 animate-spin" />
                ) : currentCachedEntry?.pinned ? (
                  <PinOff className="h-3 w-3" />
                ) : (
                  <Pin className="h-3 w-3" />
                )}
                <span>
                  {currentCachedEntry?.pinned ? '取消固定' : '固定离线'}
                </span>
              </button>
            </div>
            {currentCachedEntry && (
              <div
                className="mt-1 flex items-center gap-1.5 text-[10.5px]"
                style={{ color: 'var(--text-muted)' }}
              >
                <span>
                  {currentCachedEntry.quality === 'original' &&
                  currentCachedEntry.format === 'original'
                    ? '原档无损'
                    : '转码副本'}
                </span>
                <span>·</span>
                <span>
                  {currentCachedEntry.pinned
                    ? '永久保留（不受 Auto LRU 淘汰）'
                    : 'Auto LRU 自动管理'}
                </span>
              </div>
            )}
          </div>
        )}

      <div
        className="flex justify-end border-t pt-2.5"
        style={{ borderColor: 'var(--border-subtle)' }}
      >
        <button
          type="button"
          onClick={() => {
            onClose()
            onOpenSettings()
          }}
          className="melo-pressable inline-flex items-center gap-1 rounded-md px-2 py-1 text-xs font-medium hover:bg-[var(--bg-hover)]"
          style={{ color: 'var(--accent-primary)' }}
        >
          <span>打开完整音频设置</span>
          <ArrowRight className="h-3.5 w-3.5" />
        </button>
      </div>
    </PopoverShell>
  )
}
