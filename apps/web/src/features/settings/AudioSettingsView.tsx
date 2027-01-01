import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  Cpu,
  Gauge,
  Globe,
  KeyRound,
  LogOut,
  RefreshCw,
  SlidersHorizontal,
  Speaker,
} from 'lucide-react'
import { lazy, Suspense, useState } from 'react'
import {
  createApiClient,
  fetchSystemStreamCapabilities,
  getApiBaseUrl,
  getApiToken,
  isTauriDesktop,
  STREAM_QUALITY_OPTIONS,
  setApiBaseUrl,
  setApiToken,
  unwrapApiData,
} from '../../api/client'
import {
  getDesktopNativePlayerStatus,
  getDesktopPrefs,
  listDesktopNativeAudioDevices,
  setDesktopNativeDevice,
  setDesktopNativeExclusive,
  upsertDesktopRemoteProfile,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { DuplicatesSummaryCard } from '../library/DuplicatesSummaryCard'
import { LibraryRootsPanel } from '../library/LibraryRootsPanel'
import { SidecarPackPanel } from '../library/SidecarPackPanel'
import { usePlayerStore } from '../player/playerStore'
import { DeviceManagementPanel } from '../stats/DeviceManagementPanel'
import { DesktopRemotePanel } from './DesktopRemotePanel'
import { DesktopSettingsPanel } from './DesktopSettingsPanel'
import { ExternalToolsCard } from './ExternalToolsCard'
import { ServerConfigPanel } from './ServerConfigPanel'
import { SongEditPolicyPanel } from './SongEditPolicyPanel'
import { StorageCachePanel } from './StorageCachePanel'
import { TaskCenterPanel } from './TaskCenterPanel'

const LazyLibraryMaintenanceModal = lazy(() =>
  import('../library/LibraryMaintenanceModal').then((m) => ({
    default: m.LibraryMaintenanceModal,
  })),
)

interface AudioSettingsViewProps {
  onNotify: (msg: string) => void
}

/**
 * 音频引擎与连接设置视图：
 * - 出声通道切换（Web 浏览器前端本机播放 vs 遥控 Daemon 纯 Rust 引擎）
 * - 本机声卡枚举与一键独占/Bit-Perfect 切换
 * - 远端 Daemon 地址与单 Bearer Token 鉴权配置
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element`
 */
export function AudioSettingsView({ onNotify }: AudioSettingsViewProps) {
  const queryClient = useQueryClient()
  const isDesktop = isTauriDesktop()
  const connectionMode = useDesktopOfflineStore((s) => s.connectionMode)
  const activeProfileId = useDesktopOfflineStore((s) => s.activeProfileId)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const setOutputTarget = usePlayerStore((s) => s.setOutputTarget)
  const nativeAudioStatus = usePlayerStore((s) => s.nativeAudioStatus)
  const setNativeAudioStatus = usePlayerStore((s) => s.setNativeAudioStatus)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const setStreamQuality = usePlayerStore((s) => s.setStreamQuality)

  const useNativeEngine = isDesktop && outputTarget !== 'remote-daemon'

  const [baseUrl, setBaseUrlInput] = useState(() => getApiBaseUrl())
  const [token, setTokenInput] = useState(() => getApiToken())
  const [duplicatesModalOpen, setDuplicatesModalOpen] = useState(false)

  const { data: desktopPrefs } = useQuery({
    queryKey: ['desktop-prefs'],
    queryFn: getDesktopPrefs,
    enabled: isDesktop,
  })
  const activeRemoteProfile =
    isDesktop && connectionMode === 'remote' && activeProfileId
      ? (desktopPrefs?.remote_profiles.find((p) => p.id === activeProfileId) ??
        null)
      : null

  const syncCacheQualityMutation = useMutation({
    mutationFn: async () => {
      if (!activeRemoteProfile) return null
      return await upsertDesktopRemoteProfile({
        ...activeRemoteProfile,
        cache_quality: streamQuality,
        cache_format: streamQuality === 'original' ? 'original' : 'm4a',
      })
    },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      onNotify('✓ 已将当前流媒体音质同步为远端离线缓存默认音质')
    },
    onError: (err) => {
      onNotify(
        `同步离线缓存音质失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const { data: streamCaps } = useQuery({
    queryKey: ['system-stream-capabilities'],
    queryFn: fetchSystemStreamCapabilities,
    staleTime: 60_000,
  })

  const { data: serverAudioStatus } = useQuery({
    queryKey: ['audio-status'],
    enabled: !useNativeEngine,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/audio/status')
      return unwrapApiData(resp)
    },
  })

  const { data: nativeStatusQuery } = useQuery({
    queryKey: ['desktop-native-audio-status'],
    enabled: useNativeEngine,
    queryFn: async () => {
      const snap = await getDesktopNativePlayerStatus()
      if (snap) setNativeAudioStatus(snap.audio_status)
      return snap?.audio_status ?? null
    },
  })

  const { data: serverDevicesData } = useQuery({
    queryKey: ['audio-devices'],
    enabled: !useNativeEngine,
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/audio/devices')
      return unwrapApiData(resp)
    },
  })

  const {
    data: nativeDevices = [],
    refetch: refetchNativeDevices,
    isFetching: nativeDevicesFetching,
  } = useQuery({
    queryKey: ['desktop-native-audio-devices'],
    enabled: useNativeEngine,
    queryFn: listDesktopNativeAudioDevices,
  })

  const audioStatus = useNativeEngine
    ? (nativeAudioStatus ?? nativeStatusQuery ?? undefined)
    : serverAudioStatus
  const deviceList = useNativeEngine
    ? nativeDevices
    : (serverDevicesData?.devices ?? [])

  const configMutation = useMutation({
    mutationFn: async (body: {
      exclusive_mode?: boolean | null
      output_device?: string | null
    }) => {
      if (useNativeEngine) {
        let snap = null
        if (body.exclusive_mode !== undefined && body.exclusive_mode !== null) {
          snap = await setDesktopNativeExclusive(body.exclusive_mode)
        }
        if (body.output_device !== undefined) {
          const normalized =
            body.output_device && body.output_device.trim().length > 0
              ? body.output_device.trim()
              : null
          snap = await setDesktopNativeDevice(normalized)
        }
        const resolved = snap?.audio_status ?? nativeAudioStatus
        if (resolved) {
          setNativeAudioStatus(resolved)
        }
        return resolved ?? { exclusive_mode: Boolean(body.exclusive_mode) }
      }
      const api = createApiClient()
      const resp = await api.POST('/api/audio/config', { body })
      return unwrapApiData(resp)
    },
    onSuccess: (next, variables) => {
      if (useNativeEngine) {
        void queryClient.invalidateQueries({
          queryKey: ['desktop-native-audio-status'],
        })
      } else {
        void queryClient.invalidateQueries({ queryKey: ['audio-status'] })
      }
      if (variables.output_device !== undefined) {
        onNotify(
          variables.output_device
            ? `✓ 已切换输出声卡：${variables.output_device}`
            : '✓ 已恢复系统默认输出声卡',
        )
        return
      }
      onNotify(
        next.exclusive_mode
          ? '✓ 已开启独占 / Bit-Perfect 模式（下一次切歌生效）'
          : '✓ 已切换为共享高精度重采样模式',
      )
    },
    onError: (err) => {
      onNotify(
        `音频配置失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const { data: authStatus } = useQuery({
    queryKey: ['auth-status'],
    queryFn: async () => {
      const api = createApiClient()
      const resp = await api.GET('/api/auth/status')
      return unwrapApiData(resp)
    },
  })

  const logoutMutation = useMutation({
    mutationFn: async () => {
      const api = createApiClient()
      const resp = await api.DELETE('/api/auth/session')
      return unwrapApiData(resp)
    },
    onSuccess: () => {
      setApiToken('')
      setTokenInput('')
      void queryClient.invalidateQueries()
      onNotify('已退出当前自托管会话')
    },
  })

  const saveConnection = () => {
    setApiBaseUrl(baseUrl)
    setApiToken(token)
    void queryClient.invalidateQueries()
    onNotify('✓ 已保存连接与 Bearer Token 配置并刷新数据')
  }

  return (
    <section className="flex-1 overflow-y-auto p-4 md:p-5">
      <div className="mx-auto w-full max-w-[1040px] space-y-4">
        <DesktopSettingsPanel onNotify={onNotify} />
        <DesktopRemotePanel onNotify={onNotify} />
        <ServerConfigPanel onNotify={onNotify} />
        <TaskCenterPanel onNotify={onNotify} />
        <LibraryRootsPanel onNotify={onNotify} />
        <DuplicatesSummaryCard
          onNotify={onNotify}
          onOpenWorkspace={() => setDuplicatesModalOpen(true)}
        />
        {duplicatesModalOpen && (
          <Suspense fallback={null}>
            <LazyLibraryMaintenanceModal
              open
              initialTab="duplicates"
              onClose={() => setDuplicatesModalOpen(false)}
              onNotify={onNotify}
            />
          </Suspense>
        )}
        <SongEditPolicyPanel onNotify={onNotify} />
        <SidecarPackPanel onNotify={onNotify} />
        <StorageCachePanel onNotify={onNotify} />

        {/* Stream Quality & On-Demand Transcode Strategy */}
        <div
          className="rounded-[10px] border p-4"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="mb-1 flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2 font-semibold">
              <Gauge
                className="h-4 w-4"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>远程流媒体音质与按需转码</span>
            </div>
            {streamCaps && (
              <span
                className="font-mono-num rounded-full border px-2.5 py-0.5 text-[11px]"
                style={{
                  borderColor: streamCaps.transcode_available
                    ? 'var(--signal-exclusive)'
                    : 'rgba(245, 158, 11, 0.5)',
                  background: streamCaps.transcode_available
                    ? 'var(--signal-exclusive-soft)'
                    : 'rgba(245, 158, 11, 0.1)',
                  color: streamCaps.transcode_available
                    ? 'var(--signal-exclusive)'
                    : '#d97706',
                }}
              >
                {streamCaps.transcode_available
                  ? `${streamCaps.ffmpeg_version ?? 'ffmpeg'} · ${streamCaps.supported_formats.length > 0 ? streamCaps.supported_formats.map((f) => f.toUpperCase()).join('/') : 'Opus/MP3'} 流式低延迟转码就绪`
                  : '未检测到 ffmpeg · 自动原音质直出'}
              </span>
            )}
          </div>
          <p
            className="mb-3 text-xs"
            style={{ color: 'var(--text-secondary)' }}
          >
            按当前网络带宽与本地存储场景统一调节流媒体播放音质（局域网 /
            无损优先推荐「原音质」，移动网络 /
            省空间推荐「均衡」或「省流」）；源文件若已是兼容低码率有损格式会自动智能直通，绝不二次劣化。
          </p>

          {activeRemoteProfile && (
            <div
              className="mb-3 flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2 text-xs"
              style={{
                background: 'var(--bg-elevated)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div style={{ color: 'var(--text-secondary)' }}>
                远端档案「
                <span
                  className="font-medium"
                  style={{ color: 'var(--text-primary)' }}
                >
                  {activeRemoteProfile.name}
                </span>
                」离线缓存策略：
                <span className="font-mono-num ml-1 font-medium">
                  {activeRemoteProfile.cache_quality === 'original'
                    ? '原档无损'
                    : `${activeRemoteProfile.cache_quality} / ${activeRemoteProfile.cache_format}`}
                </span>
                （边播边存按当前流式音质落盘，手动固定按档案策略下载）
              </div>
              {activeRemoteProfile.cache_quality === streamQuality ? (
                <span
                  className="rounded-full border px-2 py-0.5 text-[11px] font-medium"
                  style={{
                    borderColor: 'rgba(16, 185, 129, 0.4)',
                    background: 'rgba(16, 185, 129, 0.1)',
                    color: '#10b981',
                  }}
                >
                  已与流媒体音质对齐
                </span>
              ) : (
                <button
                  type="button"
                  disabled={syncCacheQualityMutation.isPending}
                  onClick={() => syncCacheQualityMutation.mutate()}
                  className="rounded-md border px-2.5 py-1 text-[11px] font-medium hover:bg-[var(--bg-hover)] disabled:opacity-50"
                  style={{
                    borderColor: 'var(--accent-primary)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  同步设为离线缓存音质
                </button>
              )}
            </div>
          )}

          {streamCaps && !streamCaps.transcode_available && (
            <div className="mb-3 flex items-start gap-2 rounded-lg border border-amber-500/35 bg-amber-500/10 px-3 py-2 text-xs text-amber-700 dark:text-amber-300">
              <AlertTriangle className="mt-0.5 h-4 w-4 shrink-0" />
              <div>
                服务端当前未检测到可用的 <code>ffmpeg</code>（或配置中关闭了{' '}
                <code>stream.transcode_enabled</code>
                ），选择省流/均衡/高音质档位时会自动优雅降级为原文件直出。可在宿主机安装{' '}
                <code>ffmpeg</code> 后重启 daemon 开启按需转码。
              </div>
            </div>
          )}

          <div className="grid grid-cols-1 gap-2 sm:grid-cols-2 lg:grid-cols-4">
            {STREAM_QUALITY_OPTIONS.map((opt) => {
              const selected = streamQuality === opt.value
              return (
                <button
                  key={opt.value}
                  type="button"
                  onClick={() => {
                    setStreamQuality(opt.value)
                    onNotify(`✓ 已切换流媒体音质：${opt.shortLabel}`)
                  }}
                  className="rounded-lg border p-3 text-left transition"
                  style={{
                    background: selected
                      ? 'var(--accent-soft)'
                      : 'var(--bg-elevated)',
                    borderColor: selected
                      ? 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                  }}
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-medium">{opt.shortLabel}</span>
                    <span
                      className="font-mono-num text-[10.5px]"
                      style={{
                        color: selected
                          ? 'var(--accent-primary)'
                          : 'var(--text-muted)',
                      }}
                    >
                      {opt.bitrate}
                    </span>
                  </div>
                  <div
                    className="mt-1 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    {opt.description}
                  </div>
                </button>
              )
            })}
          </div>
        </div>

        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {/* Output Devices（桌面端与原生引擎置顶突出） */}
          <div
            className="rounded-[10px] border p-4"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="mb-2 flex items-center justify-between gap-2">
              <div className="flex items-center gap-2 font-semibold">
                <Speaker
                  className="h-4 w-4"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>
                  {useNativeEngine
                    ? '本机音频输出设备（原生引擎）'
                    : '远端主机音频输出设备'}
                </span>
              </div>
              {useNativeEngine && (
                <button
                  type="button"
                  disabled={nativeDevicesFetching}
                  onClick={() => void refetchNativeDevices()}
                  className="inline-flex h-6 items-center gap-1 rounded border px-2 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-50"
                  style={{
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-secondary)',
                  }}
                >
                  <RefreshCw
                    className={`h-3 w-3 ${nativeDevicesFetching ? 'animate-spin' : ''}`}
                  />
                  <span>刷新声卡</span>
                </button>
              )}
            </div>
            <div className="space-y-2">
              {deviceList.length === 0 ? (
                <div className="text-xs" style={{ color: 'var(--text-muted)' }}>
                  未枚举到声卡设备（无头服务器环境或暂未检测到音频输出设备）
                </div>
              ) : (
                deviceList.map((dev) => {
                  const selected =
                    audioStatus?.configured_device === dev.name ||
                    (!audioStatus?.configured_device && dev.is_default)
                  return (
                    <button
                      key={dev.id}
                      type="button"
                      onClick={() =>
                        configMutation.mutate({
                          output_device: dev.is_default ? '' : dev.name,
                        })
                      }
                      className="flex w-full items-center justify-between rounded-lg border px-3 py-2 text-left text-xs transition"
                      style={{
                        background: selected
                          ? 'var(--signal-exclusive-soft)'
                          : 'var(--bg-elevated)',
                        borderColor: selected
                          ? 'var(--signal-exclusive)'
                          : 'var(--border-subtle)',
                      }}
                    >
                      <div>
                        <div className="font-medium">
                          {dev.name} {dev.is_default ? '（系统默认）' : ''}
                        </div>
                        <div
                          className="font-mono-num text-[11px]"
                          style={{ color: 'var(--text-secondary)' }}
                        >
                          {dev.supported_sample_rates.join(' / ')} Hz
                        </div>
                      </div>
                      <span
                        className="font-mono-num text-[11px]"
                        style={{
                          color: selected
                            ? 'var(--signal-exclusive)'
                            : 'var(--text-muted)',
                        }}
                      >
                        {selected ? '● 已选' : '选择'}
                      </span>
                    </button>
                  )
                })
              )}
            </div>
          </div>

          {/* Exclusive / Bit-Perfect Toggle */}
          <div
            className="rounded-[10px] border p-4"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="flex items-center justify-between gap-3">
              <div>
                <div className="flex items-center gap-2 font-semibold">
                  <Cpu
                    className="h-4 w-4"
                    style={{ color: 'var(--signal-exclusive)' }}
                  />
                  <span>独占 / Bit-Perfect 直出模式</span>
                </div>
                <p
                  className="mt-1 text-xs"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  跟随曲目采样率硬件直出，旁路系统软件混音与软件音量衰减。
                </p>
              </div>
              <button
                type="button"
                disabled={configMutation.isPending}
                onClick={() =>
                  configMutation.mutate({
                    exclusive_mode: !(audioStatus?.exclusive_mode ?? false),
                  })
                }
                className="shrink-0 rounded-full border px-3 py-1 text-xs font-medium"
                style={{
                  background: audioStatus?.exclusive_mode
                    ? 'var(--signal-exclusive)'
                    : 'var(--bg-elevated)',
                  borderColor: audioStatus?.exclusive_mode
                    ? 'var(--signal-exclusive)'
                    : 'var(--border-strong)',
                  color: audioStatus?.exclusive_mode
                    ? '#fff'
                    : 'var(--text-primary)',
                }}
              >
                {audioStatus?.exclusive_mode
                  ? '已开启 Exclusive'
                  : '共享重采样模式'}
              </button>
            </div>
            <div
              className="font-mono-num mt-3 border-t pt-2.5 text-[11.5px]"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              当前声卡：
              {audioStatus?.active_device ??
                audioStatus?.configured_device ??
                '系统默认设备'}
            </div>
          </div>

          {/* Output Channel Selection：桌面端收敛进默认折叠的高级选项；Web 端直接展示常规双通道 */}
          {isDesktop ? (
            <details
              className="rounded-[10px] border p-4 lg:col-span-2"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <summary className="flex cursor-pointer list-none items-center justify-between gap-2 text-xs font-semibold">
                <span className="flex items-center gap-2">
                  <SlidersHorizontal
                    className="h-4 w-4"
                    style={{ color: 'var(--accent-primary)' }}
                  />
                  <span>高级选项（非常规出声通道）</span>
                </span>
                <span
                  className="font-normal text-[11px]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  当前：
                  {outputTarget === 'desktop-native'
                    ? '本机原生引擎（默认）'
                    : outputTarget === 'browser'
                      ? '浏览器音频'
                      : '远端主机扬声器（遥控）'}
                </span>
              </summary>
              <p
                className="mt-2 mb-3 text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                桌面端默认始终使用进程内嵌纯 Rust
                引擎驱动本机声卡。仅在排障兜底或显式遥控远端服务器扬声器时，才需要在此切换非常规出声通道。
              </p>
              <div
                className={`grid grid-cols-1 gap-2 ${
                  connectionMode === 'remote'
                    ? 'sm:grid-cols-3'
                    : 'sm:grid-cols-2'
                }`}
              >
                <button
                  type="button"
                  onClick={() => {
                    setOutputTarget('desktop-native')
                    onNotify('✓ 已切换：本机原生引擎（默认）')
                  }}
                  className="rounded-lg border p-3 text-left transition"
                  style={{
                    background:
                      outputTarget === 'desktop-native'
                        ? 'var(--signal-exclusive-soft)'
                        : 'var(--bg-elevated)',
                    borderColor:
                      outputTarget === 'desktop-native'
                        ? 'var(--signal-exclusive)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <div className="font-medium">本机原生引擎（默认）</div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    进程内直驱本机声卡，无损解码、低延迟边下边播与后台队列推进
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setOutputTarget('browser')
                    onNotify('已切换：浏览器音频（WebView 兜底）')
                  }}
                  className="rounded-lg border p-3 text-left transition"
                  style={{
                    background:
                      outputTarget === 'browser'
                        ? 'var(--accent-soft)'
                        : 'var(--bg-elevated)',
                    borderColor:
                      outputTarget === 'browser'
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <div className="font-medium">浏览器音频</div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    通过 WebView 内置音频元素拉流播放，用于轻量排查兼容问题
                  </div>
                </button>

                {connectionMode === 'remote' && (
                  <button
                    type="button"
                    onClick={() => {
                      setOutputTarget('remote-daemon')
                      onNotify('已切换：远端主机扬声器（遥控）')
                    }}
                    className="rounded-lg border p-3 text-left transition"
                    style={{
                      background:
                        outputTarget === 'remote-daemon'
                          ? 'var(--accent-soft)'
                          : 'var(--bg-elevated)',
                      borderColor:
                        outputTarget === 'remote-daemon'
                          ? 'var(--accent-primary)'
                          : 'var(--border-subtle)',
                    }}
                  >
                    <div className="font-medium">远端主机扬声器（遥控）</div>
                    <div
                      className="mt-0.5 text-[11px]"
                      style={{ color: 'var(--text-secondary)' }}
                    >
                      遥控当前连接的远端服务端本机声卡直接出声
                    </div>
                  </button>
                )}
              </div>
            </details>
          ) : (
            <div
              className="rounded-[10px] border p-4 lg:col-span-2"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
              }}
            >
              <div className="mb-1 flex items-center gap-2 font-semibold">
                <Globe
                  className="h-4 w-4"
                  style={{ color: 'var(--accent-primary)' }}
                />
                <span>播放出声方式</span>
              </div>
              <p
                className="mb-3 text-xs"
                style={{ color: 'var(--text-secondary)' }}
              >
                Web 页面默认由当前浏览器前端拉流播放；也可切换为遥控运行 daemon
                的远端主机直接出声。
              </p>
              <div className="grid grid-cols-2 gap-2">
                <button
                  type="button"
                  onClick={() => {
                    setOutputTarget('browser')
                    onNotify('已切换：在当前浏览器前端出声')
                  }}
                  className="rounded-lg border p-3 text-left transition"
                  style={{
                    background:
                      outputTarget === 'browser'
                        ? 'var(--accent-soft)'
                        : 'var(--bg-elevated)',
                    borderColor:
                      outputTarget === 'browser'
                        ? 'var(--accent-primary)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <div className="font-medium">浏览器前端播放（Web 默认）</div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    拉取 `/stream` 在打开网页的本机出声
                  </div>
                </button>

                <button
                  type="button"
                  onClick={() => {
                    setOutputTarget('remote-daemon')
                    onNotify('已切换：遥控远端主机扬声器出声')
                  }}
                  className="rounded-lg border p-3 text-left transition"
                  style={{
                    background:
                      outputTarget === 'remote-daemon'
                        ? 'var(--signal-exclusive-soft)'
                        : 'var(--bg-elevated)',
                    borderColor:
                      outputTarget === 'remote-daemon'
                        ? 'var(--signal-exclusive)'
                        : 'var(--border-subtle)',
                  }}
                >
                  <div className="font-medium">远端主机扬声器（遥控）</div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-secondary)' }}
                  >
                    遥控服务端纯 Rust 引擎输出，支持独占直出与 Gapless
                  </div>
                </button>
              </div>
            </div>
          )}

          {/* External CLI Toolchain (ffmpeg / yt-dlp) */}
          <ExternalToolsCard onNotify={onNotify} />

          {/* Listening Device Management */}
          <DeviceManagementPanel onNotify={onNotify} />

          {/* Remote Daemon & Single Bearer Token */}
          <div
            className="rounded-[10px] border p-4"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
            }}
          >
            <div className="mb-2 flex items-center gap-2 font-semibold">
              <KeyRound
                className="h-4 w-4"
                style={{ color: 'var(--accent-primary)' }}
              />
              <span>Daemon 连接与单 Bearer Token</span>
            </div>
            <div className="space-y-2.5">
              <label className="flex flex-col gap-1">
                <span
                  className="text-[11px]"
                  style={{ color: 'var(--text-secondary)' }}
                >
                  Daemon 基础地址（本机同源留空即可）
                </span>
                <input
                  value={baseUrl}
                  onChange={(e) => setBaseUrlInput(e.target.value)}
                  placeholder="例如 http://192.168.1.10:38123（留空走同源）"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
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
                  远端访问 Bearer Token（本机免登可留空）
                </span>
                <input
                  type="password"
                  value={token}
                  onChange={(e) => setTokenInput(e.target.value)}
                  placeholder="与 config.toml [auth].token 一致"
                  className="h-8 rounded-md border px-2.5 text-xs outline-none"
                  style={{
                    background: 'var(--bg-elevated)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
              </label>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={saveConnection}
                  className="rounded-md px-3 py-1.5 text-xs font-medium"
                  style={{
                    background: 'var(--text-primary)',
                    color: 'var(--bg-surface)',
                  }}
                >
                  保存并重连
                </button>
                {authStatus?.auth_enabled && (
                  <button
                    type="button"
                    disabled={logoutMutation.isPending}
                    onClick={() => logoutMutation.mutate()}
                    className="inline-flex items-center gap-1 rounded-md border px-3 py-1.5 text-xs hover:border-red-400/50 hover:text-red-500"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      color: 'var(--text-secondary)',
                    }}
                  >
                    <LogOut className="h-3.5 w-3.5" />
                    <span>退出 Cookie 会话</span>
                  </button>
                )}
              </div>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
