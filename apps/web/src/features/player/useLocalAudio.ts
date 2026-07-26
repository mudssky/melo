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

    if (currentSongId == null) {
      // 无当前曲：不在这里 pause（避免与点播竞态）；由清空队列等命令显式 pause
      return
    }

    // 仅当控制器尚未绑定该曲时同步 src；是否 play 看 intent / 已在播
    if (localAudioController.getLoadedSongId() !== currentSongId) {
      const shouldAutoplay =
        localAudioController.hasPlayIntent() || localAudioController.isPlaying()
      localAudioController.loadSong(currentSongId, shouldAutoplay)
    }
  }, [mode, currentSongId])

  return { positionSeconds, playing }
}
