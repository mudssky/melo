import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Cloud,
  CloudOff,
  Download,
  FolderOpen,
  HardDrive,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  Trash2,
} from 'lucide-react'
import { useState } from 'react'
import { isTauriDesktop, setApiBaseUrl, setApiToken } from '../../api/client'
import {
  clearDesktopAutoCache,
  deleteDesktopRemoteProfile,
  exportDesktopOfflineTrack,
  flushDesktopOfflinePlayEvents,
  getDesktopDaemonBaseUrl,
  getDesktopOfflineCacheSummary,
  getDesktopPrefs,
  listDesktopOfflineTracks,
  type OfflineCacheFormat,
  type OfflineCacheQuality,
  pickDesktopMusicFolder,
  type RemoteServerProfile,
  revealDesktopOfflineTrack,
  setDesktopConnectionMode,
  setDesktopOfflinePinned,
  upsertDesktopRemoteProfile,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'

interface DesktopRemotePanelProps {
  onNotify: (msg: string) => void
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  if (bytes < 1024 * 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`
  }
  return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`
}

/**
 * 桌面端远端服务端档案（Profile）与三件套离线缓存池管理面板（仅 Tauri 桌面端展示）：
 * - 在「本机独立模式」与多个远端服务端档案（如 `ser8`）之间一键切换；
 * - 按设备配置默认缓存音质与封装（Windows/Linux 推荐原音质无损，macOS 推荐 AAC 256k `.m4a`）及 Auto LRU 容量上限；
 * - 展示 Auto LRU 与 Pinned 固定离线池体积占用、清理自动缓存、补报离线听歌统计、导出可读副本与打开缓存目录。
 *
 * # 参数
 * - `onNotify`：通知回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function DesktopRemotePanel({ onNotify }: DesktopRemotePanelProps) {
  const queryClient = useQueryClient()
  const isDesktop = isTauriDesktop()
  const offlineMode = useDesktopOfflineStore((s) => s.offlineMode)
  const setConnectionContext = useDesktopOfflineStore(
    (s) => s.setConnectionContext,
  )
  const setPendingPlayEventsCount = useDesktopOfflineStore(
    (s) => s.setPendingPlayEventsCount,
  )

  const [formOpen, setFormOpen] = useState(false)
  const [name, setName] = useState('')
  const [baseUrl, setBaseUrl] = useState('http://melo.internal')
  const [token, setToken] = useState('')
  const [cacheQuality, setCacheQuality] =
    useState<OfflineCacheQuality>('original')
  const [cacheFormat, setCacheFormat] = useState<OfflineCacheFormat>('original')
  const [maxAutoGb, setMaxAutoGb] = useState('10')

  const { data: prefs } = useQuery({
    queryKey: ['desktop-prefs'],
    queryFn: getDesktopPrefs,
    enabled: isDesktop,
  })

  const activeProfileId = prefs?.active_profile_id ?? null
  const activeProfile =
    prefs?.remote_profiles.find((p) => p.id === activeProfileId) ?? null

  const { data: cacheSummary } = useQuery({
    queryKey: ['desktop-offline-summary', activeProfileId],
    queryFn: () =>
      activeProfileId ? getDesktopOfflineCacheSummary(activeProfileId) : null,
    enabled: isDesktop && Boolean(activeProfileId),
  })

  const { data: offlineTracks = [] } = useQuery({
    queryKey: ['desktop-offline-tracks', activeProfileId],
    queryFn: () =>
      activeProfileId ? listDesktopOfflineTracks(activeProfileId) : [],
    enabled: isDesktop && Boolean(activeProfileId),
  })

  const switchLocalMutation = useMutation({
    mutationFn: async () => {
      const updated = await setDesktopConnectionMode('local', null)
      const localUrl = await getDesktopDaemonBaseUrl()
      if (localUrl) {
        setApiBaseUrl(localUrl)
      }
      setApiToken('')
      setConnectionContext({
        connectionMode: 'local',
        activeProfileId: null,
        activeProfileName: null,
      })
      return updated
    },
    onSuccess: () => {
      void queryClient.invalidateQueries()
      onNotify('✓ 已切换为本机独立模式（连接本机 Sidecar Daemon）')
    },
  })

  const switchRemoteMutation = useMutation({
    mutationFn: async (profile: RemoteServerProfile) => {
      const updated = await setDesktopConnectionMode('remote', profile.id)
      setApiBaseUrl(profile.base_url)
      setApiToken(profile.token)
      setConnectionContext({
        connectionMode: 'remote',
        activeProfileId: profile.id,
        activeProfileName: profile.name,
      })
      return { updated, profile }
    },
    onSuccess: ({ profile }) => {
      void queryClient.invalidateQueries()
      onNotify(`✓ 已切换至远端服务端：${profile.name}`)
    },
    onError: (err) => {
      onNotify(
        `切换远端失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const saveProfileMutation = useMutation({
    mutationFn: async () => {
      const parsedGb = Math.max(0.25, Number(maxAutoGb) || 4)
      return await upsertDesktopRemoteProfile({
        id: '',
        name: name.trim(),
        base_url: baseUrl.trim(),
        token: token.trim(),
        cache_quality: cacheQuality,
        cache_format: cacheFormat,
        max_auto_cache_bytes: Math.round(parsedGb * 1024 * 1024 * 1024),
      })
    },
    onSuccess: () => {
      setFormOpen(false)
      setName('')
      setToken('')
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      onNotify('✓ 已保存远端服务端档案')
    },
    onError: (err) => {
      onNotify(
        `保存档案失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const deleteProfileMutation = useMutation({
    mutationFn: (profileId: string) => deleteDesktopRemoteProfile(profileId),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      onNotify('✓ 已删除远端服务端档案')
    },
  })

  const clearAutoMutation = useMutation({
    mutationFn: (profileId: string) => clearDesktopAutoCache(profileId),
    onSuccess: (removed) => {
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-summary', activeProfileId],
      })
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-tracks', activeProfileId],
      })
      onNotify(`✓ 已清理 ${removed} 首自动缓存（固定离线曲目完整保留）`)
    },
  })

  const flushEventsMutation = useMutation({
    mutationFn: (profileId: string) => flushDesktopOfflinePlayEvents(profileId),
    onSuccess: (res) => {
      if (!res) return
      setPendingPlayEventsCount(res.remaining)
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-summary', activeProfileId],
      })
      onNotify(
        `✓ 离线听歌记录补报完成：新增 ${res.accepted} 条，去重 ${res.duplicates} 条，剩余 ${res.remaining} 条`,
      )
    },
    onError: (err) => {
      onNotify(
        `补报失败（可稍后重试）：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const togglePinMutation = useMutation({
    mutationFn: ({
      profileId,
      cacheKey,
      pinned,
    }: {
      profileId: string
      cacheKey: string
      pinned: boolean
    }) => setDesktopOfflinePinned(profileId, cacheKey, pinned),
    onSuccess: () => {
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-summary', activeProfileId],
      })
      void queryClient.invalidateQueries({
        queryKey: ['desktop-offline-tracks', activeProfileId],
      })
    },
  })

  if (!isDesktop) return null

  const connectionMode = prefs?.connection_mode ?? 'local'
  const profiles = prefs?.remote_profiles ?? []

  return (
    <div
      className="rounded-[10px] border p-4"
      style={{
        background: 'var(--bg-surface)',
        borderColor: 'var(--border-subtle)',
      }}
    >
      <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-2">
          {offlineMode ? (
            <CloudOff className="h-4 w-4 text-amber-500" />
          ) : (
            <Cloud
              className="h-4 w-4"
              style={{ color: 'var(--accent-primary)' }}
            />
          )}
          <span className="text-xs font-semibold">
            远端服务端与离线缓存池（三件套明文存储）
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          <button
            type="button"
            onClick={() => switchLocalMutation.mutate()}
            className="melo-pressable inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] font-medium"
            style={{
              borderColor:
                connectionMode === 'local'
                  ? 'var(--accent-primary)'
                  : 'var(--border-subtle)',
              background:
                connectionMode === 'local'
                  ? 'var(--accent-soft)'
                  : 'transparent',
              color:
                connectionMode === 'local'
                  ? 'var(--accent-primary)'
                  : 'var(--text-secondary)',
            }}
          >
            <HardDrive className="h-3 w-3" />
            <span>本机独立模式</span>
          </button>
          <button
            type="button"
            onClick={() => setFormOpen((prev) => !prev)}
            className="melo-pressable inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] hover:bg-[var(--bg-hover)]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          >
            <Plus className="h-3 w-3" />
            <span>添加远端服务</span>
          </button>
        </div>
      </div>

      {formOpen && (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (name.trim() && baseUrl.trim()) saveProfileMutation.mutate()
          }}
          className="mb-3 grid grid-cols-1 gap-2 rounded-lg border p-3 md:grid-cols-2"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <input
            type="text"
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder="档案名称（如 ser8 家庭曲库）"
            className="h-8 rounded-md border px-2.5 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <input
            type="text"
            value={baseUrl}
            onChange={(e) => setBaseUrl(e.target.value)}
            placeholder="服务端地址（如 http://melo.internal）"
            className="h-8 rounded-md border px-2.5 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <input
            type="password"
            value={token}
            onChange={(e) => setToken(e.target.value)}
            placeholder="Bearer Token（免登服务可留空）"
            className="h-8 rounded-md border px-2.5 text-xs outline-none"
            style={{
              background: 'var(--bg-surface)',
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-primary)',
            }}
          />
          <div className="flex items-center gap-1.5">
            <select
              value={`${cacheQuality}:${cacheFormat}`}
              onChange={(e) => {
                const [q, f] = e.target.value.split(':') as [
                  OfflineCacheQuality,
                  OfflineCacheFormat,
                ]
                setCacheQuality(q)
                setCacheFormat(f)
              }}
              className="h-8 flex-1 rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              <option value="original:original">
                原音质无损（台式机推荐）
              </option>
              <option value="high:m4a">AAC 256k .m4a（macOS 推荐）</option>
              <option value="balanced:m4a">AAC 192k .m4a（省空间）</option>
              <option value="saver:m4a">省流 .m4a</option>
            </select>
            <input
              type="number"
              min={1}
              max={500}
              value={maxAutoGb}
              onChange={(e) => setMaxAutoGb(e.target.value)}
              className="h-8 w-20 rounded-md border px-2 text-xs outline-none"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
              title="Auto LRU 上限（GB）"
            />
            <span
              className="text-[11px]"
              style={{ color: 'var(--text-muted)' }}
            >
              GB
            </span>
          </div>
          <div className="flex justify-end gap-2 md:col-span-2">
            <button
              type="button"
              onClick={() => setFormOpen(false)}
              className="h-7 rounded-md border px-3 text-xs"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-secondary)',
              }}
            >
              取消
            </button>
            <button
              type="submit"
              disabled={!name.trim() || !baseUrl.trim()}
              className="h-7 rounded-md px-3 text-xs font-medium disabled:opacity-45"
              style={{ background: 'var(--accent-primary)', color: '#fff' }}
            >
              保存档案
            </button>
          </div>
        </form>
      )}

      {/* Saved Profiles */}
      {profiles.length > 0 && (
        <div className="mb-3 space-y-1.5">
          {profiles.map((profile) => {
            const isActive =
              connectionMode === 'remote' && activeProfileId === profile.id
            return (
              <div
                key={profile.id}
                className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2"
                style={{
                  borderColor: isActive
                    ? 'var(--accent-primary)'
                    : 'var(--border-subtle)',
                  background: isActive
                    ? 'var(--accent-soft)'
                    : 'var(--bg-elevated)',
                }}
              >
                <div className="min-w-0">
                  <div className="flex items-center gap-2 text-xs font-medium">
                    <span>{profile.name}</span>
                    <span
                      className="font-mono-num text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {profile.base_url}
                    </span>
                  </div>
                  <div
                    className="mt-0.5 text-[11px]"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    缓存策略：{profile.cache_quality} / {profile.cache_format} ·
                    Auto LRU 上限 {formatBytes(profile.max_auto_cache_bytes)}
                  </div>
                </div>
                <div className="flex items-center gap-1.5">
                  <button
                    type="button"
                    disabled={isActive}
                    onClick={() => switchRemoteMutation.mutate(profile)}
                    className="h-7 rounded-md border px-2.5 text-[11px] font-medium disabled:opacity-60"
                    style={{
                      borderColor: 'var(--border-subtle)',
                      background: 'var(--bg-surface)',
                      color: 'var(--text-primary)',
                    }}
                  >
                    {isActive ? '当前连接' : '连接'}
                  </button>
                  <button
                    type="button"
                    aria-label={`删除 ${profile.name}`}
                    onClick={() => deleteProfileMutation.mutate(profile.id)}
                    className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-red-500/10 hover:text-red-500"
                    style={{ color: 'var(--text-muted)' }}
                  >
                    <Trash2 className="h-3.5 w-3.5" />
                  </button>
                </div>
              </div>
            )
          })}
        </div>
      )}

      {/* Active Remote Profile Cache Pool Summary */}
      {activeProfile && cacheSummary && (
        <div
          className="space-y-2.5 rounded-lg border p-3"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
            <div className="space-y-0.5">
              <div className="font-medium">
                {activeProfile.name} · 离线缓存池（{cacheSummary.total_tracks}{' '}
                首）
              </div>
              <div
                className="font-mono-num text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                自动缓存：{formatBytes(cacheSummary.auto_bytes)} /{' '}
                {formatBytes(cacheSummary.max_auto_cache_bytes)}（
                {cacheSummary.auto_tracks} 首） · 固定离线：
                {formatBytes(cacheSummary.pinned_bytes)}（
                {cacheSummary.pinned_tracks} 首） · 封面/歌词：
                {formatBytes(
                  cacheSummary.artwork_bytes + cacheSummary.lyrics_bytes,
                )}
              </div>
            </div>
            <div className="flex flex-wrap items-center gap-1.5">
              {cacheSummary.pending_play_events > 0 && (
                <button
                  type="button"
                  disabled={flushEventsMutation.isPending}
                  onClick={() => flushEventsMutation.mutate(activeProfile.id)}
                  className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] font-medium"
                  style={{
                    borderColor: 'var(--accent-primary)',
                    color: 'var(--accent-primary)',
                  }}
                >
                  <RefreshCw className="h-3 w-3" />
                  <span>补报离线统计 ({cacheSummary.pending_play_events})</span>
                </button>
              )}
              <button
                type="button"
                disabled={
                  cacheSummary.auto_tracks === 0 || clearAutoMutation.isPending
                }
                onClick={() => clearAutoMutation.mutate(activeProfile.id)}
                className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-[11px] disabled:opacity-45"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-secondary)',
                }}
              >
                <Trash2 className="h-3 w-3" />
                <span>清理自动缓存</span>
              </button>
            </div>
          </div>

          {offlineTracks.length > 0 && (
            <div className="max-h-48 space-y-1 overflow-y-auto pt-1">
              {offlineTracks.map((track) => (
                <div
                  key={track.cache_key}
                  className="flex items-center justify-between gap-2 rounded-md border px-2.5 py-1.5 text-xs"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                  }}
                >
                  <div className="min-w-0">
                    <div className="truncate font-medium">
                      {track.title} · {track.artist}
                    </div>
                    <div
                      className="font-mono-num text-[10px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      {track.pinned ? '已固定保护' : '自动 LRU'} ·{' '}
                      {formatBytes(track.audio_bytes)} · {track.quality}/
                      {track.format}
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    <button
                      type="button"
                      title={
                        track.pinned ? '取消固定离线' : '固定离线（防淘汰）'
                      }
                      onClick={() =>
                        togglePinMutation.mutate({
                          profileId: activeProfile.id,
                          cacheKey: track.cache_key,
                          pinned: !track.pinned,
                        })
                      }
                      className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
                      style={{
                        color: track.pinned
                          ? 'var(--accent-primary)'
                          : 'var(--text-muted)',
                      }}
                    >
                      {track.pinned ? (
                        <PinOff className="h-3.5 w-3.5" />
                      ) : (
                        <Pin className="h-3.5 w-3.5" />
                      )}
                    </button>
                    <button
                      type="button"
                      title="导出可读明文副本（含歌词）"
                      onClick={() => {
                        void pickDesktopMusicFolder().then(async (dir) => {
                          if (!dir) return
                          try {
                            const out = await exportDesktopOfflineTrack(
                              activeProfile.id,
                              track.cache_key,
                              dir,
                            )
                            if (out) onNotify(`✓ 已导出可读副本：${out}`)
                          } catch (err) {
                            onNotify(
                              `导出失败：${err instanceof Error ? err.message : String(err)}`,
                            )
                          }
                        })
                      }}
                      className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <Download className="h-3.5 w-3.5" />
                    </button>
                    <button
                      type="button"
                      title="在文件管理器中显示"
                      onClick={() =>
                        void revealDesktopOfflineTrack(
                          activeProfile.id,
                          track.cache_key,
                        )
                      }
                      className="flex h-7 w-7 items-center justify-center rounded-md hover:bg-[var(--bg-hover)]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      <FolderOpen className="h-3.5 w-3.5" />
                    </button>
                  </div>
                </div>
              ))}
            </div>
          )}
        </div>
      )}
    </div>
  )
}
