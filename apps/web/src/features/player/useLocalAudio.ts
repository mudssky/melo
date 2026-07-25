import { useEffect, useState } from 'react'

import { pausePlayer } from '@/api/player'
import { usePlaybackStore } from '@/stores/playbackStore'

import { localAudioController } from './localAudio'

export type LocalAudioViewState = {
  /** local 模式进度秒数。 */
  positionSeconds: number
  /** local 模式是否正在播放。 */
  playing: boolean
}

/**
 * 将 playbackStore 的 mode / current_song 同步到 HTMLAudioElement。
 *
 * remote 模式：暂停本地音频，不参与解码。
 * local 模式：按 daemon 当前曲目加载 stream，并在切歌时自动续播意图跟随。
 *
 * @returns local 视图状态
 */
export function useLocalAudio(): LocalAudioViewState {
  const mode = usePlaybackStore((s) => s.mode)
  const currentSongId = usePlaybackStore(
    (s) => s.snapshot.current_song?.song_id,
  )
  const volumePercent = usePlaybackStore((s) => s.snapshot.volume_percent)
  const muted = usePlaybackStore((s) => s.snapshot.muted)
  const daemonPlaying =
    usePlaybackStore((s) => s.snapshot.playback_state) === 'playing'

  const [positionSeconds, setPositionSeconds] = useState(0)
  const [playing, setPlaying] = useState(false)

  useEffect(() => {
    const offPosition = localAudioController.onPosition(setPositionSeconds)
    const offPlaying = localAudioController.onPlaying(setPlaying)
    return () => {
      offPosition()
      offPlaying()
    }
  }, [])

  // volume / mute 跟随快照（local 与 remote 共用 UI 控件）
  useEffect(() => {
    if (mode !== 'local') {
      return
    }
    localAudioController.setVolume(volumePercent)
    localAudioController.setMuted(muted)
  }, [mode, volumePercent, muted])

  // mode 与曲目变化时加载 stream；切到 local 时尽量让 daemon 静音出声权
  useEffect(() => {
    if (mode !== 'local') {
      localAudioController.pause()
      setPlaying(false)
      return
    }

    // daemon 出声权让出：失败不阻塞本地播放
    void pausePlayer().catch(() => {
      // ignore
    })

    if (currentSongId == null) {
      localAudioController.pause()
      setPlaying(false)
      return
    }

    // 若此前 daemon 在播，或本地已在播，则自动续播
    const shouldAutoplay = daemonPlaying || localAudioController.isPlaying()
    localAudioController.loadSong(currentSongId, shouldAutoplay)
  }, [mode, currentSongId, daemonPlaying])

  return { positionSeconds, playing }
}
