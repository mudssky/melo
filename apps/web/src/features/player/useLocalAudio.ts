import { useEffect, useState } from 'react'

import { usePlaybackStore } from '@/stores/playbackStore'

import { localAudioController } from './localAudio'

export type LocalAudioViewState = {
  /** 浏览器播放进度秒数。 */
  positionSeconds: number
  /** 浏览器是否正在出声。 */
  playing: boolean
}

/**
 * current_song 变化时如何驱动 local audio 的纯决策（禁止盲目 pause）。
 *
 * @param loadedSongId 控制器已绑定的 songId
 * @param currentSongId 快照当前曲；null/undefined 表示无当前曲
 * @param hasPlayIntent 用户是否希望出声
 * @param isPlaying 控制器是否正在播
 * @returns load 计划；`null` 表示不动（含「无当前曲也不 pause」）
 */
export function resolveLocalSongLoadPlan(
  loadedSongId: number | null,
  currentSongId: number | null | undefined,
  hasPlayIntent: boolean,
  isPlaying: boolean,
): { songId: number; autoplay: boolean } | null {
  if (currentSongId == null) {
    return null
  }
  if (loadedSongId === currentSongId) {
    return null
  }
  return {
    songId: currentSongId,
    autoplay: hasPlayIntent || isPlaying,
  }
}

/**
 * 将 store 的 mode / current_song 与 HTMLAudio 对齐。
 *
 * 注意：切歌/点播的 play 由 playNow 与 commandNext/Prev/Toggle 显式驱动；
 * 本 hook **禁止**在 current_song 更新时盲目 pause，否则会打断手势内的 play()。
 *
 * @returns 浏览器播放视图状态
 */
export function useLocalAudio(): LocalAudioViewState {
  const mode = usePlaybackStore((s) => s.mode)
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const volumePercent = usePlaybackStore((s) => s.snapshot.volume_percent)
  const muted = usePlaybackStore((s) => s.snapshot.muted)

  const [positionSeconds, setPositionSeconds] = useState(0)
  const [playing, setPlaying] = useState(() => localAudioController.isPlaying())

  useEffect(() => {
    const offPosition = localAudioController.onPosition(setPositionSeconds)
    const offPlaying = localAudioController.onPlaying(setPlaying)
    setPlaying(localAudioController.isPlaying())
    setPositionSeconds(localAudioController.getPosition())
    return () => {
      offPosition()
      offPlaying()
    }
  }, [])

  useEffect(() => {
    if (mode !== 'local') {
      return
    }
    localAudioController.setVolume(volumePercent)
    localAudioController.setMuted(muted)
  }, [mode, volumePercent, muted])

  useEffect(() => {
    if (mode !== 'local') {
      // 离开浏览器模式才停本地出声
      localAudioController.pause()
      setPlaying(false)
      return
    }

    const plan = resolveLocalSongLoadPlan(
      localAudioController.getLoadedSongId(),
      currentSongId,
      localAudioController.hasPlayIntent(),
      localAudioController.isPlaying(),
    )
    if (!plan) {
      return
    }

    // bootstrap / select 等安静路径：load 但不 play；可恢复进度
    localAudioController.loadSong(plan.songId, plan.autoplay)
    if (!plan.autoplay) {
      const restored =
        usePlaybackStore.getState().snapshot.position_seconds ?? 0
      if (restored > 0) {
        localAudioController.seek(restored)
      }
    }
  }, [mode, currentSongId])

  return { positionSeconds, playing }
}
