import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef } from 'react'
import {
  buildSongArtworkUrl,
  createApiClient,
  getApiBaseUrl,
  isTauriDesktop,
  setApiBaseUrl,
  unwrapApiData,
} from '../api/client'
import { usePlayerStore } from '../features/player/playerStore'
import {
  dispatchDesktopMediaAction,
  getDesktopDaemonBaseUrl,
  subscribeDesktopFilesDropped,
  subscribeDesktopMediaActions,
  syncDesktopMediaMetadata,
} from './bridge'

interface DesktopRuntimeBridgeProps {
  onNotify: (msg: string) => void
}

/**
 * 桌面端运行态无界面桥接器（仅在 Tauri 容器内生效，Web 浏览器零开销）：
 * - 启动时若未手动指定远端地址，自动绑定本机 sidecar daemon 地址；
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
export function DesktopRuntimeBridge({ onNotify }: DesktopRuntimeBridgeProps) {
  const queryClient = useQueryClient()
  const notifyRef = useRef(onNotify)
  notifyRef.current = onNotify

  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)

  const currentTrack =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null

  // 1. 启动时自动对齐本机 sidecar baseUrl，并绑定媒体动作与拖拽事件
  useEffect(() => {
    if (!isTauriDesktop()) return
    let disposed = false
    const cleanups: Array<() => void> = []

    void (async () => {
      if (!getApiBaseUrl()) {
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
    })()

    return () => {
      disposed = true
      for (const fn of cleanups) {
        fn()
      }
    }
  }, [queryClient])

  // 2. 曲目或播放态变化时同步 OS 媒体控制中心元信息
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

  return null
}
