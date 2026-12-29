import { useQuery } from '@tanstack/react-query'
import {
  Activity,
  ArrowRight,
  Gauge,
  Globe,
  Radio,
  Speaker,
  X,
} from 'lucide-react'
import {
  type AudioEngineStatus,
  createApiClient,
  detectPreferredStreamFormat,
  fetchSystemStreamCapabilities,
  formatStreamQualityLabel,
  probeSongStreamSignal,
  STREAM_QUALITY_OPTIONS,
  type StreamFormat,
  type StreamQuality,
  unwrapApiData,
} from '../../api/client'
import { PopoverShell } from '../../components/MotionPrimitives'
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

interface AudioStatusPopoverProps {
  open: boolean
  audioStatus?: AudioEngineStatus
  placement?: 'bottom' | 'immersive'
  onClose: () => void
  onToggleExclusive: () => void
  onOpenSettings: () => void
  onNotify: (msg: string) => void
}

/**
 * 底部播放栏与沉浸播放页共用的轻量「音质与出声通道浮窗」：
 * 向上弹出展示出声通道（浏览器 / Daemon）、四档流媒体音质与码率说明、实时信号链路，并保留入口前往完整音频设置。
 *
 * # 参数
 * - `open`：是否展示浮层
 * - `audioStatus`：纯 Rust 音频引擎状态
 * - `placement`：弹出锚点位置（主底栏上方或沉浸页底栏上方）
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
  onClose,
  onToggleExclusive,
  onOpenSettings,
  onNotify,
}: AudioStatusPopoverProps) {
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const setOutputTarget = usePlayerStore((s) => s.setOutputTarget)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const setStreamQuality = usePlayerStore((s) => s.setStreamQuality)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null
  const preferredFormat = detectPreferredStreamFormat()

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

  return (
    <PopoverShell
      open={open}
      onClose={onClose}
      ariaLabel="音频与流状态"
      className={
        placement === 'immersive'
          ? 'fixed right-6 bottom-[92px] w-80 max-w-[calc(100vw-2rem)]'
          : 'fixed right-4 bottom-[86px] w-80 max-w-[calc(100vw-2rem)]'
      }
    >
      <div className="mb-3 flex items-center justify-between">
        <div className="flex items-center gap-1.5 font-semibold">
          <Radio
            className="h-4 w-4"
            style={{ color: 'var(--accent-primary)' }}
          />
          <span>音频与流式输出</span>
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

      {/* 出声通道切换 */}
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
              setOutputTarget('daemon')
              onNotify('✓ 已切换为遥控 Daemon 引擎')
            }}
            className="melo-pressable flex items-center justify-center gap-1.5 rounded-md border py-1.5 text-xs font-medium"
            style={{
              background:
                outputTarget === 'daemon'
                  ? 'var(--accent-soft)'
                  : 'var(--bg-elevated)',
              borderColor:
                outputTarget === 'daemon'
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
              color:
                outputTarget === 'daemon'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            <Speaker className="h-3.5 w-3.5" />
            <span>遥控 Daemon</span>
          </button>
        </div>
      </div>

      {/* 按通道展示对应控制 */}
      {outputTarget === 'browser' ? (
        <div className="mb-3">
          <div className="mb-1.5 flex items-center justify-between text-[11px]">
            <span
              className="flex items-center gap-1 font-medium"
              style={{ color: 'var(--text-secondary)' }}
            >
              <Gauge className="h-3.5 w-3.5" />
              流媒体音质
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
                  ? `${(streamCaps.default_format ?? 'opus').toUpperCase()} 流式就绪`
                  : '无 ffmpeg · 原音直出'}
              </span>
            )}
          </div>
          <div className="grid grid-cols-2 gap-1.5">
            {STREAM_QUALITY_OPTIONS.map((opt) => {
              const active = streamQuality === opt.value
              const resolved = formatStreamQualityLabel(
                opt.value,
                preferredFormat,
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

          {currentTrack && (sourceSpecText || signalProbe) && (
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
      ) : (
        <div
          className="mb-3 rounded-md border p-2.5 text-xs"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center justify-between">
            <span style={{ color: 'var(--text-secondary)' }}>
              Daemon 独占直出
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
