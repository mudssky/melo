import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  getApiBaseUrl,
  getApiToken,
  isTauriDesktop,
  setApiBaseUrl,
  setApiToken,
  unwrapApiData,
} from '../api/client'
import { useActiveLyricIndex } from '../features/player/AnimatedLyricLine'
import { getLivePlaybackSeconds } from '../features/player/audioAnalyser'
import { buildDesktopLyricsSyncPayload } from '../features/player/desktopLyricsControl'
import { usePlayerSkinStore } from '../features/player/playerSkinStore'
import { usePlayerStore } from '../features/player/playerStore'
import { useRichSongLyrics } from '../features/player/useSongLyrics'
import {
  checkDesktopUpdate,
  dispatchDesktopMediaAction,
  flushDesktopOfflinePlayEvents,
  getDesktopDaemonBaseUrl,
  getDesktopOfflineCacheSummary,
  getDesktopPrefs,
  getDesktopWindowState,
  type RemoteConnectionTestResult,
  refreshDesktopNativeAudioDevice,
  setDesktopBrowserAudioActive,
  subscribeDesktopFilesDropped,
  subscribeDesktopLyricsState,
  subscribeDesktopMediaActions,
  subscribeDesktopTrayActions,
  subscribeDesktopWindowMode,
  syncDesktopLyricsOverlay,
  syncDesktopMediaMetadata,
  testDesktopRemoteConnection,
  uploadDesktopFilesToRemote,
} from './bridge'
import { useDesktopOfflineStore } from './offlineStore'

interface DesktopRuntimeBridgeProps {
  onNotify: (msg: string) => void
  onOpenSettings?: () => void
}

/**
 * 桌面端运行态无界面桥接器（仅在 Tauri 容器内生效，Web 浏览器零开销）：
 * - 启动时按 `desktop.json` 恢复「本机独立模式」或「远端自托管 Profile」连接配置；
 * - 远端模式下周期性探活 `/api/health`，断网自动进入「离线只读听歌模式」，重连自动幂等补报离线播放事件；
 * - 监听托盘菜单 / 全局媒体快捷键 / OS 媒体控制中心动作并驱动播放器；
 * - 监听原生文件/文件夹拖拽，自动调用 `/api/open` 打开并入列；
 * - 将当前曲目元信息与播放状态同步至 OS 媒体控制中心（SMTC / MPRIS / Now Playing）。
 *
 * # 参数
 * - `onNotify`：Toast 提示回调
 *
 * # 返回值
 * - `null`
 */
export function DesktopRuntimeBridge({
  onNotify,
  onOpenSettings,
}: DesktopRuntimeBridgeProps) {
  const queryClient = useQueryClient()
  const notifyRef = useRef(onNotify)
  notifyRef.current = onNotify
  const openSettingsRef = useRef(onOpenSettings)
  openSettingsRef.current = onOpenSettings

  const desktopLyricsOpen = useDesktopOfflineStore((s) => s.desktopLyricsOpen)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  // 仅在桌面端开启独立悬浮歌词窗时订阅精细进度，Web 端及常态按 5 秒分桶避免 4Hz 空转重渲染
  const positionSeconds = usePlayerStore((s) =>
    isTauriDesktop() && desktopLyricsOpen
      ? s.positionSeconds
      : Math.floor(s.positionSeconds / 5) * 5,
  )

  const connectionMode = useDesktopOfflineStore((s) => s.connectionMode)
  const activeProfileId = useDesktopOfflineStore((s) => s.activeProfileId)
  const connectionRevision = useDesktopOfflineStore((s) => s.connectionRevision)
  const lyricsFontFamily = usePlayerSkinStore((s) => s.lyricsFontFamily)
  const lyricsFontId = usePlayerSkinStore((s) => s.lyricsFontId)
  const lyricsFontWeight = usePlayerSkinStore((s) => s.lyricsFontWeight)

  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  // 1. 启动时恢复 Profile / sidecar 连接，并绑定媒体动作与拖拽事件
  useEffect(() => {
    if (!isTauriDesktop()) return
    let disposed = false
    const cleanups: Array<() => void> = []

    void (async () => {
      const prefs = await getDesktopPrefs()
      if (!disposed && prefs) {
        const offlineStore = useDesktopOfflineStore.getState()
        if (prefs.connection_mode === 'remote' && prefs.active_profile_id) {
          const active = prefs.remote_profiles.find(
            (p) => p.id === prefs.active_profile_id,
          )
          if (active) {
            setApiBaseUrl(active.base_url)
            setApiToken(active.token)
            offlineStore.setConnectionContext({
              connectionMode: 'remote',
              activeProfileId: active.id,
              activeProfileName: active.name,
            })
            void queryClient.invalidateQueries()
          }
        } else {
          offlineStore.setConnectionContext({
            connectionMode: 'local',
            activeProfileId: null,
            activeProfileName: null,
          })
          // 本地模式下若历史停留在远端主机扬声器，自动切回本机原生引擎
          if (usePlayerStore.getState().outputTarget === 'remote-daemon') {
            usePlayerStore.getState().setOutputTarget('desktop-native')
          }
          if (!getApiBaseUrl()) {
            const localUrl = await getDesktopDaemonBaseUrl()
            if (!disposed && localUrl) {
              setApiBaseUrl(localUrl)
              void queryClient.invalidateQueries()
            }
          }
        }
      } else if (!getApiBaseUrl()) {
        const localUrl = await getDesktopDaemonBaseUrl()
        if (!disposed && localUrl) {
          setApiBaseUrl(localUrl)
          void queryClient.invalidateQueries()
        }
      }

      const unlistenMedia = await subscribeDesktopMediaActions((action) => {
        const store = usePlayerStore.getState()
        dispatchDesktopMediaAction(action, {
          togglePlay: store.togglePlay,
          setPlaying: store.setPlaying,
          stepNext: () => store.stepNext(false),
          stepPrev: store.stepPrev,
        })
      })
      if (disposed) {
        unlistenMedia()
      } else {
        cleanups.push(unlistenMedia)
      }

      const unlistenDrop = await subscribeDesktopFilesDropped((paths) => {
        if (paths.length === 0) return
        const offlineState = useDesktopOfflineStore.getState()
        if (offlineState.connectionMode === 'remote') {
          if (offlineState.offlineMode) {
            notifyRef.current(
              '当前处于离线模式，恢复联网后可拖放上传到远端曲库',
            )
            return
          }
          const baseUrl = getApiBaseUrl()
          if (!baseUrl) {
            notifyRef.current('远端服务端地址未就绪，暂时无法上传音频文件')
            return
          }
          const token = getApiToken()
          notifyRef.current('正在上传拖放的音频文件到远端曲库…')
          void (async () => {
            try {
              const summary = await uploadDesktopFilesToRemote(
                paths,
                baseUrl,
                token,
              )
              if (!summary) return
              if (summary.uploaded_count > 0) {
                void queryClient.invalidateQueries({ queryKey: ['songs'] })
                void queryClient.invalidateQueries({ queryKey: ['library'] })
                void queryClient.invalidateQueries({
                  queryKey: ['library-songs'],
                })
                void queryClient.invalidateQueries({
                  queryKey: ['library-stats'],
                })
                void queryClient.invalidateQueries({
                  queryKey: ['library-albums'],
                })
                void queryClient.invalidateQueries({
                  queryKey: ['library-artists'],
                })
                void queryClient.invalidateQueries({
                  queryKey: ['library-recent'],
                })
              }
              if (summary.uploaded_count === 0 && summary.failed_count === 0) {
                notifyRef.current(
                  summary.skipped_count > 0
                    ? `未找到受支持的音频文件（已跳过 ${summary.skipped_count} 项）`
                    : '未找到可上传的音频文件',
                )
                return
              }
              const parts = [`已上传 ${summary.uploaded_count} 首到远端曲库`]
              if (summary.skipped_count > 0) {
                parts.push(`跳过 ${summary.skipped_count} 项`)
              }
              if (summary.failed_count > 0) {
                const firstErr = summary.errors[0]
                parts.push(
                  firstErr
                    ? `失败 ${summary.failed_count} 项（${firstErr}）`
                    : `失败 ${summary.failed_count} 项`,
                )
              }
              notifyRef.current(parts.join('，'))
            } catch (err) {
              notifyRef.current(
                `远端拖放上传失败：${err instanceof Error ? err.message : String(err)}`,
              )
            }
          })()
          return
        }

        const target = paths[0]
        if (!target) return
        void (async () => {
          try {
            const api = createApiClient()
            const resp = await api.POST('/api/open', {
              body: { target, mode: 'cli' },
            })
            unwrapApiData(resp)
            void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
            void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
            notifyRef.current(`已通过桌面拖拽打开：${target}`)
          } catch (err) {
            notifyRef.current(
              `拖拽打开失败：${err instanceof Error ? err.message : String(err)}`,
            )
          }
        })()
      })
      if (disposed) {
        unlistenDrop()
      } else {
        cleanups.push(unlistenDrop)
      }

      const unlistenWinMode = await subscribeDesktopWindowMode((mode) => {
        useDesktopOfflineStore
          .getState()
          .setMiniModeState(
            mode.mini_mode,
            mode.playlist_expanded,
            mode.mini_docked_right,
            mode.mini_edge_hidden,
          )
      })
      if (disposed) unlistenWinMode()
      else cleanups.push(unlistenWinMode)

      const unlistenLyricsState = await subscribeDesktopLyricsState((state) => {
        useDesktopOfflineStore
          .getState()
          .setDesktopLyricsState(state.open, state.locked)
      })
      if (disposed) unlistenLyricsState()
      else cleanups.push(unlistenLyricsState)

      // 挂载时从 Rust 真源对齐迷你态与独立桌面歌词窗的开关/穿透锁状态
      const initialWinState = await getDesktopWindowState()
      if (!disposed && initialWinState) {
        const offlineStore = useDesktopOfflineStore.getState()
        offlineStore.setMiniModeState(
          initialWinState.mini_mode,
          initialWinState.mini_playlist_expanded,
          initialWinState.mini_docked_right,
          initialWinState.mini_edge_hidden,
        )
        offlineStore.setDesktopLyricsState(
          initialWinState.desktop_lyrics_open,
          initialWinState.desktop_lyrics_locked,
        )
      }

      const unlistenTrayAction = await subscribeDesktopTrayActions((action) => {
        if (action === 'open_settings') {
          openSettingsRef.current?.()
          return
        }
        if (action === 'browser_audio_protected_hide') {
          notifyRef.current(
            '当前正在使用浏览器音频播放，已自动降级为仅隐藏窗口以免中断播歌',
          )
          return
        }
        if (action === 'check_update') {
          notifyRef.current('正在检查桌面端新版本…')
          void checkDesktopUpdate()
            .then((info) => {
              if (disposed) return
              if (info?.available) {
                useDesktopOfflineStore.getState().setAvailableUpdate(info)
                openSettingsRef.current?.()
                notifyRef.current(
                  `✓ 发现新版本 v${info.version}，可在设置页一键安装更新`,
                )
              } else {
                notifyRef.current('✓ 当前已是最新桌面端版本')
              }
            })
            .catch(() => {
              if (!disposed) {
                notifyRef.current('检查更新失败，请稍后在设置页重试')
              }
            })
        }
      })
      if (disposed) unlistenTrayAction()
      else cleanups.push(unlistenTrayAction)

      // 启动后静默检查一次更新（绝不弹窗打断听歌，仅在发现新版本时亮起侧栏/设置温和红点）
      try {
        const updateInfo = await checkDesktopUpdate()
        if (!disposed && updateInfo?.available) {
          useDesktopOfflineStore.getState().setAvailableUpdate(updateInfo)
        }
      } catch {
        // 离线或无更新源时静默忽略
      }
    })()

    return () => {
      disposed = true
      for (const fn of cleanups) {
        fn()
      }
    }
  }, [queryClient])

  // 1.5 本地 ↔ 远端后端上下文变化时自动确保桌面端输出目标安全收敛并刷新原生声卡设备
  useEffect(() => {
    if (!isTauriDesktop()) return
    void activeProfileId
    void connectionRevision
    const player = usePlayerStore.getState()
    if (connectionMode === 'local' && player.outputTarget === 'remote-daemon') {
      player.setOutputTarget('desktop-native')
    }
    let disposed = false
    void refreshDesktopNativeAudioDevice().then(({ status }) => {
      if (disposed) return
      if (status) {
        usePlayerStore.getState().setNativeAudioStatus(status.audio_status)
      }
      void queryClient.invalidateQueries({
        queryKey: ['desktop-native-audio-devices'],
      })
      void queryClient.invalidateQueries({
        queryKey: ['desktop-native-audio-status'],
      })
    })
    return () => {
      disposed = true
    }
  }, [connectionMode, activeProfileId, connectionRevision, queryClient])

  // 2. 远端模式连通性探活、离线只读降级、精准错误诊断与重连自动幂等补报离线播放事件
  useEffect(() => {
    if (!isTauriDesktop() || connectionMode !== 'remote' || !activeProfileId) {
      return
    }
    // 订阅 revision 变化以便编辑当前激活档案或手动点击重测时立即重探
    void connectionRevision
    let disposed = false

    const probeAndSync = async () => {
      const base = getApiBaseUrl()
      if (!base) return
      const token = getApiToken()
      let reachable = false
      let webviewStatus: number | null = null
      let webviewErrorMsg: string | null = null
      try {
        const controller = new AbortController()
        const timer = window.setTimeout(() => controller.abort(), 3500)
        const headers: Record<string, string> = {}
        if (token) {
          headers.Authorization = `Bearer ${token}`
        }
        const resp = await fetch(`${base}/api/system/me`, {
          method: 'GET',
          headers,
          signal: controller.signal,
        })
        window.clearTimeout(timer)
        webviewStatus = resp.status
        reachable = resp.ok
      } catch (err) {
        reachable = false
        webviewErrorMsg = err instanceof Error ? err.message : String(err)
      }
      if (disposed) return

      let diagnostic: RemoteConnectionTestResult | null = null
      if (!reachable) {
        try {
          const nativeDiag = await testDesktopRemoteConnection(base, token)
          if (nativeDiag && !nativeDiag.ok) {
            diagnostic = nativeDiag
          } else if (nativeDiag?.ok) {
            diagnostic = {
              ok: false,
              code: 'webview_blocked',
              summary: '桌面端 WebView 请求被拦截',
              detail: `原生层可连通 ${base}，但 WebView 发起请求失败（${webviewStatus ? `HTTP ${webviewStatus}` : (webviewErrorMsg ?? '未知错误')}）。`,
              suggestion:
                '请检查系统代理、HTTP/HTTPS 混合内容策略，或确认服务端已返回正确的 CORS 响应头。',
              cors_config_snippet: null,
              http_status: webviewStatus,
              server_version: nativeDiag.server_version,
              latency_ms: nativeDiag.latency_ms,
              auth_required: nativeDiag.auth_required,
              cors_ok: false,
            }
          }
        } catch {
          // 忽略原生诊断自身异常，回退兜底摘要
        }
        if (!diagnostic) {
          diagnostic = {
            ok: false,
            code: 'network_unreachable',
            summary: webviewStatus
              ? `远端服务端返回 HTTP ${webviewStatus}`
              : '无法连接到远端服务端',
            detail: webviewErrorMsg
              ? `请求 ${base}/api/system/me 失败：${webviewErrorMsg}`
              : `请求 ${base}/api/system/me 返回 HTTP ${webviewStatus ?? '未知状态'}。`,
            suggestion:
              '请前往「设置 → 远端服务端」点击「测试连接」查看完整排查建议。',
            cors_config_snippet: null,
            http_status: webviewStatus,
            server_version: null,
            latency_ms: null,
            auth_required: null,
            cors_ok: null,
          }
        }
      }
      if (disposed) return

      const store = useDesktopOfflineStore.getState()
      const wasOffline = store.offlineMode
      store.setOfflineMode(!reachable)
      store.setConnectionDiagnostic(reachable ? null : diagnostic)

      const summary = await getDesktopOfflineCacheSummary(activeProfileId)
      if (!disposed && summary) {
        store.setPendingPlayEventsCount(summary.pending_play_events)
        if (reachable && summary.pending_play_events > 0) {
          try {
            const flushed = await flushDesktopOfflinePlayEvents(activeProfileId)
            if (!disposed && flushed) {
              store.setPendingPlayEventsCount(flushed.remaining)
              if (flushed.accepted > 0) {
                notifyRef.current(
                  `✓ 远端已恢复连接，已自动补报 ${flushed.accepted} 条离线听歌记录`,
                )
              }
            }
          } catch {
            // 补报失败保留队列，下次探测再自动重试
          }
        }
      }

      if (!wasOffline && !reachable) {
        notifyRef.current(
          diagnostic
            ? `远端连接异常：${diagnostic.summary}（已切换为离线只读模式）`
            : '远端服务端暂不可达，已自动切换为离线只读听歌模式',
        )
      } else if (wasOffline && reachable) {
        void queryClient.invalidateQueries()
      }
    }

    void probeAndSync()
    const interval = window.setInterval(() => {
      void probeAndSync()
    }, 20_000)
    const onOnline = () => void probeAndSync()
    const onOffline = () => {
      useDesktopOfflineStore.getState().setOfflineMode(true)
    }
    window.addEventListener('online', onOnline)
    window.addEventListener('offline', onOffline)

    return () => {
      disposed = true
      window.clearInterval(interval)
      window.removeEventListener('online', onOnline)
      window.removeEventListener('offline', onOffline)
    }
  }, [activeProfileId, connectionMode, connectionRevision, queryClient])

  // 2.5 实时同步浏览器 <audio> 活跃播放状态，保护 WebView 不在浏览器播放途中被销毁
  useEffect(() => {
    if (!isTauriDesktop()) return
    const browserAudioActive = outputTarget === 'browser' && isPlaying
    void setDesktopBrowserAudioActive(browserAudioActive)
  }, [isPlaying, outputTarget])

  useEffect(() => {
    if (!isTauriDesktop()) return
    return () => {
      void setDesktopBrowserAudioActive(false)
    }
  }, [])

  // 3. 曲目或播放态变化时同步 OS 媒体控制中心元信息
  const positionBucket = Math.floor(positionSeconds / 5)
  useEffect(() => {
    if (!isTauriDesktop()) return
    void syncDesktopMediaMetadata({
      title: currentTrack?.title ?? null,
      artist: currentTrack?.artist ?? null,
      album: currentTrack?.album ?? null,
      cover_url: currentTrack ? buildSongArtworkUrl(currentTrack.id) : null,
      is_playing: isPlaying,
      position_seconds: currentTrack ? positionBucket * 5 : null,
      duration_seconds:
        durationSeconds > 0
          ? durationSeconds
          : (currentTrack?.durationSeconds ?? null),
    })
  }, [currentTrack, durationSeconds, isPlaying, positionBucket])

  // 4. 独立桌面悬浮歌词窗开启时，实时同步富歌词快照（含逐字时间轴、译文与精确时钟锚点）
  const currentSongId = currentTrack?.id ?? null
  const { data: overlayLyricsData, timedLines: overlayLines } =
    useRichSongLyrics(
      currentSongId,
      isTauriDesktop() && desktopLyricsOpen,
      durationSeconds || currentTrack?.durationSeconds,
    )

  const activeLyricIdx = useActiveLyricIndex(
    isTauriDesktop() && desktopLyricsOpen && overlayLines.length > 0,
    isPlaying,
    overlayLines,
    positionSeconds,
  )

  const syncKey = `${currentSongId ?? 'none'}:${activeLyricIdx}:${overlayLines.length}:${overlayLyricsData?.raw?.length ?? 0}:${isPlaying ? 1 : 0}:${lyricsFontFamily ?? ''}:${lyricsFontId ?? ''}:${lyricsFontWeight}`

  const emitLyricsSnapshot = useCallback(
    (fallbackSeconds?: number) => {
      const storePos =
        fallbackSeconds ?? usePlayerStore.getState().positionSeconds
      const livePos = isPlaying ? getLivePlaybackSeconds(storePos) : storePos
      const payload = buildDesktopLyricsSyncPayload({
        richLines: overlayLines,
        plainLyrics:
          overlayLyricsData?.plain ??
          overlayLyricsData?.lyrics ??
          overlayLyricsData?.raw,
        positionSeconds: livePos,
        isPlaying,
        track: currentTrack,
        font: {
          family: lyricsFontFamily,
          id: lyricsFontId,
          weight: lyricsFontWeight,
        },
      })
      void syncDesktopLyricsOverlay(payload)
      return { livePos, key: syncKey, isPlaying, payload }
    },
    [
      currentTrack,
      isPlaying,
      lyricsFontFamily,
      lyricsFontId,
      lyricsFontWeight,
      overlayLines,
      overlayLyricsData?.lyrics,
      overlayLyricsData?.plain,
      overlayLyricsData?.raw,
      syncKey,
    ],
  )

  const emitLyricsSnapshotRef = useRef(emitLyricsSnapshot)
  emitLyricsSnapshotRef.current = emitLyricsSnapshot

  const lastSyncAnchorRef = useRef<{
    key: string
    position: number
    perfMs: number
    isPlaying: boolean
  } | null>(null)

  // 独立歌词窗刚打开时立即推送并在短暂窗口期重试，确保新 WebView 挂载完毕即可立刻拿到首帧歌词
  useEffect(() => {
    if (!isTauriDesktop() || !desktopLyricsOpen) {
      lastSyncAnchorRef.current = null
      return
    }
    const pushNow = () => {
      const emitted = emitLyricsSnapshotRef.current()
      lastSyncAnchorRef.current = {
        key: emitted.key,
        position: emitted.livePos,
        perfMs: performance.now(),
        isPlaying: emitted.isPlaying,
      }
    }
    pushNow()
    const retryDelays = [140, 420, 900]
    const timers = retryDelays.map((delay) => window.setTimeout(pushNow, delay))
    return () => {
      for (const timer of timers) {
        window.clearTimeout(timer)
      }
    }
  }, [desktopLyricsOpen])

  // 切行、切歌、播停、换字体、Seek 跳变（>0.35s）或周期性校时（1.5s）时推送精确锚点
  useEffect(() => {
    if (!isTauriDesktop() || !desktopLyricsOpen) return
    const nowMs = performance.now()
    const prev = lastSyncAnchorRef.current
    const livePos = isPlaying
      ? getLivePlaybackSeconds(positionSeconds)
      : positionSeconds

    let shouldEmit = !prev || prev.key !== syncKey
    if (!shouldEmit && prev) {
      const elapsedSec = Math.max(0, (nowMs - prev.perfMs) / 1000)
      const expectedPos = prev.isPlaying
        ? prev.position + elapsedSec
        : prev.position
      const drift = Math.abs(livePos - expectedPos)
      if (drift > 0.35 || (isPlaying && elapsedSec >= 1.5)) {
        shouldEmit = true
      }
    }

    if (shouldEmit) {
      emitLyricsSnapshot(positionSeconds)
      lastSyncAnchorRef.current = {
        key: syncKey,
        position: livePos,
        perfMs: nowMs,
        isPlaying,
      }
    }
  }, [
    desktopLyricsOpen,
    emitLyricsSnapshot,
    isPlaying,
    positionSeconds,
    syncKey,
  ])

  return null
}
