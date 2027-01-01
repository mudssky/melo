import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  Cloud,
  CloudOff,
  Copy,
  Download,
  Eye,
  EyeOff,
  FolderOpen,
  HardDrive,
  Loader2,
  Pencil,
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
  type RemoteConnectionTestResult,
  type RemoteServerProfile,
  refreshDesktopNativeAudioDevice,
  revealDesktopOfflineTrack,
  setDesktopConnectionMode,
  setDesktopOfflinePinned,
  testDesktopRemoteConnection,
  upsertDesktopRemoteProfile,
} from '../../desktop/bridge'
import { useDesktopOfflineStore } from '../../desktop/offlineStore'
import { formatBytes } from '../../lib/format'
import { usePlayerStore } from '../player/playerStore'

interface DesktopRemotePanelProps {
  onNotify: (msg: string) => void
}

interface ConnectionDiagnosticBoxProps {
  result: RemoteConnectionTestResult
  onNotify: (msg: string) => void
  onEdit?: () => void
  onRetest?: () => void
  retesting?: boolean
}

/**
 * 远端连接测试与故障诊断结果展示卡片：
 * - 成功时展示服务端版本、延迟与鉴权状态；
 * - 失败时明确区分网络不可达 / TLS 证书 / 403 CORS 拦截 / 401 Token 错误，并提供修复建议与配置一键复制。
 */
function ConnectionDiagnosticBox({
  result,
  onNotify,
  onEdit,
  onRetest,
  retesting = false,
}: ConnectionDiagnosticBoxProps) {
  const isOk = result.ok
  const borderColor = isOk
    ? 'rgba(16, 185, 129, 0.4)'
    : result.code === 'cors_blocked' ||
        result.code === 'auth_invalid' ||
        result.code === 'auth_required'
      ? 'rgba(245, 158, 11, 0.45)'
      : 'rgba(239, 68, 68, 0.4)'
  const background = isOk
    ? 'rgba(16, 185, 129, 0.08)'
    : result.code === 'cors_blocked' ||
        result.code === 'auth_invalid' ||
        result.code === 'auth_required'
      ? 'rgba(245, 158, 11, 0.09)'
      : 'rgba(239, 68, 68, 0.08)'

  const handleCopySnippet = async () => {
    if (!result.cors_config_snippet) return
    try {
      await navigator.clipboard.writeText(result.cors_config_snippet)
      onNotify('✓ 已复制服务端 cors_origins 配置片段')
    } catch {
      onNotify('复制失败，请手动选中上方配置片段复制')
    }
  }

  return (
    <div
      role={isOk ? 'status' : 'alert'}
      className="space-y-1.5 rounded-lg border px-3 py-2.5 text-xs"
      style={{ borderColor, background }}
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 items-start gap-2">
          {isOk ? (
            <CheckCircle2 className="mt-0.5 h-3.5 w-3.5 shrink-0 text-emerald-500" />
          ) : (
            <AlertTriangle className="mt-0.5 h-3.5 w-3.5 shrink-0 text-amber-500" />
          )}
          <div className="min-w-0 space-y-0.5">
            <div
              className="font-medium"
              style={{ color: 'var(--text-primary)' }}
            >
              {result.summary}
            </div>
            <div
              className="text-[11px]"
              style={{ color: 'var(--text-secondary)' }}
            >
              {result.detail}
            </div>
          </div>
        </div>
        {(onEdit || onRetest) && (
          <div className="flex shrink-0 items-center gap-1.5">
            {onEdit && (
              <button
                type="button"
                onClick={onEdit}
                className="inline-flex h-6 items-center gap-1 rounded border px-2 text-[11px] hover:bg-black/10"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                <Pencil className="h-3 w-3" />
                <span>编辑配置</span>
              </button>
            )}
            {onRetest && (
              <button
                type="button"
                disabled={retesting}
                onClick={onRetest}
                className="inline-flex h-6 items-center gap-1 rounded border px-2 text-[11px] hover:bg-black/10 disabled:opacity-50"
                style={{
                  borderColor: 'var(--border-subtle)',
                  color: 'var(--text-primary)',
                }}
              >
                {retesting ? (
                  <Loader2 className="h-3 w-3 animate-spin" />
                ) : (
                  <RefreshCw className="h-3 w-3" />
                )}
                <span>重新测试</span>
              </button>
            )}
          </div>
        )}
      </div>

      {result.suggestion && (
        <div
          className="text-[11px] leading-relaxed"
          style={{ color: 'var(--text-primary)' }}
        >
          建议：{result.suggestion}
        </div>
      )}

      {result.cors_config_snippet && (
        <div
          className="flex items-start justify-between gap-2 rounded-md border p-2 font-mono text-[10px]"
          style={{
            background: 'var(--bg-surface)',
            borderColor: 'var(--border-subtle)',
            color: 'var(--text-primary)',
          }}
        >
          <pre className="min-w-0 flex-1 overflow-x-auto whitespace-pre-wrap break-all">
            {result.cors_config_snippet}
          </pre>
          <button
            type="button"
            onClick={() => void handleCopySnippet()}
            className="inline-flex h-6 shrink-0 items-center gap-1 rounded border px-2 text-[10px] hover:bg-[var(--bg-hover)]"
            style={{
              borderColor: 'var(--border-subtle)',
              color: 'var(--text-secondary)',
            }}
          >
            <Copy className="h-3 w-3" />
            <span>复制配置</span>
          </button>
        </div>
      )}
    </div>
  )
}

/**
 * 桌面端远端服务端档案（Profile）与三件套离线缓存池管理面板（仅 Tauri 桌面端展示）：
 * - 在「本机独立模式」与多个远端服务端档案（如家庭 NAS）之间一键切换；
 * - 支持新建与编辑已有档案、保存前与卡片内一键测试连接（精准诊断网络/TLS/CORS 403/401 鉴权）；
 * - 按网络与存储场景配置默认缓存音质与封装（局域网充裕存储可选原音质无损，节省空间可选 AAC `.m4a`）及 Auto LRU 容量上限；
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
  const connectionDiagnostic = useDesktopOfflineStore(
    (s) => s.connectionDiagnostic,
  )
  const setConnectionContext = useDesktopOfflineStore(
    (s) => s.setConnectionContext,
  )
  const setOfflineMode = useDesktopOfflineStore((s) => s.setOfflineMode)
  const setConnectionDiagnostic = useDesktopOfflineStore(
    (s) => s.setConnectionDiagnostic,
  )
  const bumpConnectionRevision = useDesktopOfflineStore(
    (s) => s.bumpConnectionRevision,
  )
  const setPendingPlayEventsCount = useDesktopOfflineStore(
    (s) => s.setPendingPlayEventsCount,
  )

  const [formOpen, setFormOpen] = useState(false)
  const [editingProfileId, setEditingProfileId] = useState<string | null>(null)
  const [name, setName] = useState('')
  const [baseUrl, setBaseUrl] = useState('')
  const [token, setToken] = useState('')
  const [showToken, setShowToken] = useState(false)
  const [cacheQuality, setCacheQuality] =
    useState<OfflineCacheQuality>('original')
  const [cacheFormat, setCacheFormat] = useState<OfflineCacheFormat>('original')
  const [maxAutoGb, setMaxAutoGb] = useState('10')
  const [formTestResult, setFormTestResult] =
    useState<RemoteConnectionTestResult | null>(null)
  const [profileTestResults, setProfileTestResults] = useState<
    Record<string, RemoteConnectionTestResult>
  >({})
  const [testingProfileId, setTestingProfileId] = useState<string | null>(null)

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

  const resetForm = () => {
    setFormOpen(false)
    setEditingProfileId(null)
    setName('')
    setBaseUrl('')
    setToken('')
    setShowToken(false)
    setCacheQuality('original')
    setCacheFormat('original')
    setMaxAutoGb('10')
    setFormTestResult(null)
  }

  const openCreateForm = () => {
    setEditingProfileId(null)
    setName('')
    setBaseUrl('')
    setToken('')
    setShowToken(false)
    setCacheQuality('original')
    setCacheFormat('original')
    setMaxAutoGb('10')
    setFormTestResult(null)
    setFormOpen(true)
  }

  const openEditForm = (profile: RemoteServerProfile) => {
    setEditingProfileId(profile.id)
    setName(profile.name)
    setBaseUrl(profile.base_url)
    setToken(profile.token)
    setShowToken(false)
    setCacheQuality(profile.cache_quality)
    setCacheFormat(profile.cache_format)
    const gb = Math.max(
      0.25,
      Math.round((profile.max_auto_cache_bytes / (1024 * 1024 * 1024)) * 10) /
        10,
    )
    setMaxAutoGb(String(gb))
    setFormTestResult(null)
    setFormOpen(true)
  }

  /** 切换本地 ↔ 远端后端后自动收敛桌面端至本机原生引擎并刷新/校验声卡，确保零手动重配即可续播。 */
  const syncDesktopNativePlaybackAfterSwitch = async () => {
    const player = usePlayerStore.getState()
    if (player.outputTarget !== 'desktop-native') {
      player.setOutputTarget('desktop-native')
    }
    const { status } = await refreshDesktopNativeAudioDevice()
    if (status) {
      usePlayerStore.getState().setNativeAudioStatus(status.audio_status)
    }
    void queryClient.invalidateQueries({
      queryKey: ['desktop-native-audio-devices'],
    })
    void queryClient.invalidateQueries({
      queryKey: ['desktop-native-audio-status'],
    })
  }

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
      setConnectionDiagnostic(null)
      await syncDesktopNativePlaybackAfterSwitch()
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
      setConnectionDiagnostic(null)
      bumpConnectionRevision()
      await syncDesktopNativePlaybackAfterSwitch()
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

  const testFormMutation = useMutation({
    mutationFn: async () => {
      return await testDesktopRemoteConnection(baseUrl.trim(), token.trim())
    },
    onSuccess: (res) => {
      if (!res) return
      setFormTestResult(res)
    },
    onError: (err) => {
      setFormTestResult({
        ok: false,
        code: 'network_unreachable',
        summary: '连接测试调用异常',
        detail: err instanceof Error ? err.message : String(err),
        suggestion: '请检查服务端地址格式后重试。',
        cors_config_snippet: null,
        http_status: null,
        server_version: null,
        latency_ms: null,
        auth_required: null,
        cors_ok: null,
      })
    },
  })

  const handleTestProfile = async (profile: RemoteServerProfile) => {
    setTestingProfileId(profile.id)
    try {
      const res = await testDesktopRemoteConnection(
        profile.base_url,
        profile.token,
      )
      if (!res) return
      setProfileTestResults((prev) => ({ ...prev, [profile.id]: res }))
      if (
        (prefs?.connection_mode ?? 'local') === 'remote' &&
        activeProfileId === profile.id
      ) {
        setOfflineMode(!res.ok)
        setConnectionDiagnostic(res.ok ? null : res)
        if (res.ok) {
          void queryClient.invalidateQueries()
        }
      }
    } catch (err) {
      const fallback: RemoteConnectionTestResult = {
        ok: false,
        code: 'network_unreachable',
        summary: '连接测试调用异常',
        detail: err instanceof Error ? err.message : String(err),
        suggestion: '请稍后重试。',
        cors_config_snippet: null,
        http_status: null,
        server_version: null,
        latency_ms: null,
        auth_required: null,
        cors_ok: null,
      }
      setProfileTestResults((prev) => ({ ...prev, [profile.id]: fallback }))
    } finally {
      setTestingProfileId((cur) => (cur === profile.id ? null : cur))
    }
  }

  const saveProfileMutation = useMutation({
    mutationFn: async (options?: { connectAfterSave?: boolean }) => {
      const parsedGb = Math.max(0.25, Number(maxAutoGb) || 4)
      const isEditing = Boolean(editingProfileId)
      const prevIds = new Set((prefs?.remote_profiles ?? []).map((p) => p.id))
      const updated = await upsertDesktopRemoteProfile({
        id: editingProfileId ?? '',
        name: name.trim(),
        base_url: baseUrl.trim(),
        token: token.trim(),
        cache_quality: cacheQuality,
        cache_format: cacheFormat,
        max_auto_cache_bytes: Math.round(parsedGb * 1024 * 1024 * 1024),
      })
      const savedProfile =
        (editingProfileId
          ? updated?.remote_profiles.find((p) => p.id === editingProfileId)
          : updated?.remote_profiles.find((p) => !prevIds.has(p.id))) ??
        updated?.remote_profiles[updated.remote_profiles.length - 1] ??
        null

      const shouldConnect =
        Boolean(options?.connectAfterSave) ||
        (isEditing &&
          (prefs?.connection_mode ?? 'local') === 'remote' &&
          activeProfileId === editingProfileId)

      if (savedProfile && shouldConnect) {
        if (options?.connectAfterSave) {
          await setDesktopConnectionMode('remote', savedProfile.id)
        }
        setApiBaseUrl(savedProfile.base_url)
        setApiToken(savedProfile.token)
        setConnectionContext({
          connectionMode: 'remote',
          activeProfileId: savedProfile.id,
          activeProfileName: savedProfile.name,
        })
        setConnectionDiagnostic(null)
        bumpConnectionRevision()
        await syncDesktopNativePlaybackAfterSwitch()
      }

      return { updated, savedProfile, isEditing, shouldConnect }
    },
    onSuccess: ({ savedProfile, isEditing, shouldConnect }) => {
      resetForm()
      if (savedProfile) {
        setProfileTestResults((prev) => {
          const next = { ...prev }
          delete next[savedProfile.id]
          return next
        })
      }
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      if (shouldConnect) {
        void queryClient.invalidateQueries()
        onNotify(
          isEditing
            ? `✓ 已更新并重新连接远端档案：${savedProfile?.name ?? ''}`
            : `✓ 已保存并连接远端档案：${savedProfile?.name ?? ''}`,
        )
      } else {
        onNotify(
          isEditing ? '✓ 已更新远端服务端档案' : '✓ 已保存远端服务端档案',
        )
      }
    },
    onError: (err) => {
      onNotify(
        `保存档案失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
  })

  const deleteProfileMutation = useMutation({
    mutationFn: async (profileId: string) => {
      const wasActive =
        (prefs?.connection_mode ?? 'local') === 'remote' &&
        activeProfileId === profileId
      const updated = await deleteDesktopRemoteProfile(profileId)
      if (wasActive) {
        const localUrl = await getDesktopDaemonBaseUrl()
        if (localUrl) setApiBaseUrl(localUrl)
        setApiToken('')
        setConnectionContext({
          connectionMode: 'local',
          activeProfileId: null,
          activeProfileName: null,
        })
        setConnectionDiagnostic(null)
        await syncDesktopNativePlaybackAfterSwitch()
      }
      return { updated, profileId, wasActive }
    },
    onSuccess: ({ profileId, wasActive }) => {
      if (editingProfileId === profileId) {
        resetForm()
      }
      setProfileTestResults((prev) => {
        const next = { ...prev }
        delete next[profileId]
        return next
      })
      void queryClient.invalidateQueries({ queryKey: ['desktop-prefs'] })
      if (wasActive) {
        void queryClient.invalidateQueries()
      }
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
  const isEditingActive =
    Boolean(editingProfileId) &&
    connectionMode === 'remote' &&
    activeProfileId === editingProfileId

  const activeFallbackDiagnostic: RemoteConnectionTestResult | null =
    connectionMode === 'remote' && activeProfile
      ? connectionDiagnostic && !connectionDiagnostic.ok
        ? connectionDiagnostic
        : offlineMode
          ? {
              ok: false,
              code: 'network_unreachable',
              summary: `远端服务端（${activeProfile.name}）当前无法连接`,
              detail: `无法从桌面端访问 ${activeProfile.base_url}，已自动切换为离线只读模式。`,
              suggestion:
                '点击右侧「重新测试」获取详细原因（网络、TLS 证书、CORS 拦截或 401 密钥校验）。',
              cors_config_snippet: null,
              http_status: null,
              server_version: null,
              latency_ms: null,
              auth_required: null,
              cors_ok: null,
            }
          : null
      : null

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
            onClick={() => {
              if (formOpen && !editingProfileId) {
                resetForm()
              } else {
                openCreateForm()
              }
            }}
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

      {/* Active Remote Profile Error Diagnostic Banner */}
      {activeFallbackDiagnostic && activeProfile && (
        <div className="mb-3">
          <ConnectionDiagnosticBox
            result={activeFallbackDiagnostic}
            onNotify={onNotify}
            onEdit={() => openEditForm(activeProfile)}
            onRetest={() => void handleTestProfile(activeProfile)}
            retesting={testingProfileId === activeProfile.id}
          />
        </div>
      )}

      {formOpen && (
        <form
          onSubmit={(e) => {
            e.preventDefault()
            if (name.trim() && baseUrl.trim()) {
              saveProfileMutation.mutate({ connectAfterSave: false })
            }
          }}
          className="mb-3 space-y-2.5 rounded-lg border p-3"
          style={{
            background: 'var(--bg-elevated)',
            borderColor: 'var(--border-subtle)',
          }}
        >
          <div className="flex items-center justify-between">
            <span
              className="text-xs font-medium"
              style={{ color: 'var(--text-primary)' }}
            >
              {editingProfileId ? '编辑远端服务端档案' : '新增远端服务端档案'}
            </span>
            <span
              className="text-[10px]"
              style={{ color: 'var(--text-muted)' }}
            >
              建议保存前先点「测试连接」验证地址、跨域与密钥
            </span>
          </div>

          <div className="grid grid-cols-1 gap-2 md:grid-cols-2">
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="档案名称（如 家庭 NAS 曲库）"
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
              onChange={(e) => {
                setBaseUrl(e.target.value)
                setFormTestResult(null)
              }}
              placeholder="服务端地址（如 http://melo.internal）"
              className="h-8 rounded-md border px-2.5 text-xs outline-none"
              style={{
                background: 'var(--bg-surface)',
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            />
            <div className="space-y-1">
              <div className="relative flex items-center">
                <input
                  type={showToken ? 'text' : 'password'}
                  value={token}
                  onChange={(e) => {
                    setToken(e.target.value)
                    setFormTestResult(null)
                  }}
                  placeholder="Bearer Token（免登服务可留空）"
                  className="h-8 w-full rounded-md border pl-2.5 pr-8 text-xs outline-none"
                  style={{
                    background: 'var(--bg-surface)',
                    borderColor: 'var(--border-subtle)',
                    color: 'var(--text-primary)',
                  }}
                />
                <button
                  type="button"
                  aria-label={showToken ? '隐藏 Token' : '显示 Token'}
                  onClick={() => setShowToken((prev) => !prev)}
                  className="absolute right-1.5 flex h-6 w-6 items-center justify-center rounded hover:bg-[var(--bg-hover)]"
                  style={{ color: 'var(--text-muted)' }}
                >
                  {showToken ? (
                    <EyeOff className="h-3.5 w-3.5" />
                  ) : (
                    <Eye className="h-3.5 w-3.5" />
                  )}
                </button>
              </div>
              <div
                className="text-[10px]"
                style={{ color: 'var(--text-muted)' }}
              >
                填入服务端 MELO_API_TOKEN（与 Web 端登录密钥相同）
              </div>
            </div>
            <div className="flex items-start gap-1.5">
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
                  原音质无损（局域网 / 充裕存储）
                </option>
                <option value="high:m4a">AAC 256k .m4a（高音质省空间）</option>
                <option value="balanced:m4a">
                  AAC 192k .m4a（均衡省空间）
                </option>
                <option value="saver:m4a">省流 .m4a（弱网低流量）</option>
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
                className="mt-2 text-[11px]"
                style={{ color: 'var(--text-muted)' }}
              >
                GB
              </span>
            </div>
          </div>

          {formTestResult && (
            <ConnectionDiagnosticBox
              result={formTestResult}
              onNotify={onNotify}
            />
          )}

          <div className="flex flex-wrap items-center justify-between gap-2 pt-0.5">
            <button
              type="button"
              disabled={!baseUrl.trim() || testFormMutation.isPending}
              onClick={() => testFormMutation.mutate()}
              className="inline-flex h-7 items-center gap-1 rounded-md border px-2.5 text-xs font-medium hover:bg-[var(--bg-hover)] disabled:opacity-45"
              style={{
                borderColor: 'var(--border-subtle)',
                color: 'var(--text-primary)',
              }}
            >
              {testFormMutation.isPending ? (
                <Loader2 className="h-3.5 w-3.5 animate-spin" />
              ) : (
                <Activity className="h-3.5 w-3.5" />
              )}
              <span>
                {testFormMutation.isPending ? '测试中...' : '测试连接'}
              </span>
            </button>
            <div className="flex items-center gap-2">
              <button
                type="button"
                onClick={resetForm}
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
                disabled={
                  !name.trim() ||
                  !baseUrl.trim() ||
                  saveProfileMutation.isPending
                }
                className="h-7 rounded-md border px-3 text-xs font-medium disabled:opacity-45"
                style={{
                  borderColor: 'var(--accent-primary)',
                  color: isEditingActive ? '#fff' : 'var(--accent-primary)',
                  background: isEditingActive
                    ? 'var(--accent-primary)'
                    : 'transparent',
                }}
              >
                {editingProfileId ? '保存修改' : '保存档案'}
              </button>
              {!isEditingActive && (
                <button
                  type="button"
                  disabled={
                    !name.trim() ||
                    !baseUrl.trim() ||
                    saveProfileMutation.isPending
                  }
                  onClick={() =>
                    saveProfileMutation.mutate({ connectAfterSave: true })
                  }
                  className="h-7 rounded-md px-3 text-xs font-medium disabled:opacity-45"
                  style={{ background: 'var(--accent-primary)', color: '#fff' }}
                >
                  保存并连接
                </button>
              )}
            </div>
          </div>
        </form>
      )}

      {/* Saved Profiles */}
      {profiles.length > 0 && (
        <div className="mb-3 space-y-2">
          {profiles.map((profile) => {
            const isActive =
              connectionMode === 'remote' && activeProfileId === profile.id
            const cardTestResult = profileTestResults[profile.id]
            const isTestingCard = testingProfileId === profile.id
            return (
              <div key={profile.id} className="space-y-1.5">
                <div
                  className="flex flex-wrap items-center justify-between gap-2 rounded-lg border px-3 py-2"
                  style={{
                    borderColor: isActive
                      ? offlineMode
                        ? 'rgba(245, 158, 11, 0.65)'
                        : 'var(--accent-primary)'
                      : 'var(--border-subtle)',
                    background: isActive
                      ? 'var(--accent-soft)'
                      : 'var(--bg-elevated)',
                  }}
                >
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2 text-xs font-medium">
                      <span>{profile.name}</span>
                      <span
                        className="font-mono-num text-[10px]"
                        style={{ color: 'var(--text-muted)' }}
                      >
                        {profile.base_url}
                      </span>
                      {isActive && (
                        <span
                          className="rounded px-1.5 py-0.5 text-[10px] font-medium"
                          style={{
                            background: offlineMode
                              ? 'rgba(245, 158, 11, 0.18)'
                              : 'rgba(16, 185, 129, 0.15)',
                            color: offlineMode ? '#f59e0b' : '#10b981',
                          }}
                        >
                          {offlineMode ? '连接异常' : '已连接'}
                        </span>
                      )}
                    </div>
                    <div
                      className="mt-0.5 text-[11px]"
                      style={{ color: 'var(--text-muted)' }}
                    >
                      缓存策略：{profile.cache_quality} / {profile.cache_format}{' '}
                      · Auto LRU 上限{' '}
                      {formatBytes(profile.max_auto_cache_bytes)}
                      {profile.token ? ' · 已配置 Token' : ' · 免登'}
                    </div>
                  </div>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      disabled={isTestingCard}
                      aria-label={`测试 ${profile.name}`}
                      onClick={() => void handleTestProfile(profile)}
                      className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] hover:bg-[var(--bg-hover)] disabled:opacity-50"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        background: 'var(--bg-surface)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      {isTestingCard ? (
                        <Loader2 className="h-3 w-3 animate-spin" />
                      ) : (
                        <Activity className="h-3 w-3" />
                      )}
                      <span>测试</span>
                    </button>
                    <button
                      type="button"
                      aria-label={`编辑 ${profile.name}`}
                      onClick={() => openEditForm(profile)}
                      className="inline-flex h-7 items-center gap-1 rounded-md border px-2 text-[11px] hover:bg-[var(--bg-hover)]"
                      style={{
                        borderColor: 'var(--border-subtle)',
                        background: 'var(--bg-surface)',
                        color: 'var(--text-secondary)',
                      }}
                    >
                      <Pencil className="h-3 w-3" />
                      <span>编辑</span>
                    </button>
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
                {cardTestResult &&
                  !(
                    isActive &&
                    activeFallbackDiagnostic &&
                    !cardTestResult.ok &&
                    activeFallbackDiagnostic.code === cardTestResult.code
                  ) && (
                    <ConnectionDiagnosticBox
                      result={cardTestResult}
                      onNotify={onNotify}
                    />
                  )}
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
