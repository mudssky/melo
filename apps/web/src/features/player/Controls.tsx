import {
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
} from 'lucide-react'

import styles from './PlayerBar.module.css'

type ControlsProps = {
  /** 当前 playback_state */
  playbackState: string
  /** 是否禁用整组控件 */
  disabled?: boolean
  /** 是否有上一首 */
  hasPrev?: boolean
  /** 是否有下一首 */
  hasNext?: boolean
  /** 循环模式 off/one/all */
  repeatMode: string
  /** 是否随机 */
  shuffleEnabled: boolean
  onToggle: () => void
  onPrev: () => void
  onNext: () => void
  onCycleRepeat: () => void
  onToggleShuffle: () => void
}

/**
 * 播放主控件：prev / play-pause / next + 模式。
 *
 * @param props 组件属性
 * @returns Controls 节点
 */
export function Controls({
  playbackState,
  disabled = false,
  hasPrev = true,
  hasNext = true,
  repeatMode,
  shuffleEnabled,
  onToggle,
  onPrev,
  onNext,
  onCycleRepeat,
  onToggleShuffle,
}: ControlsProps) {
  const playing = playbackState === 'playing'
  const playLabel = playing ? '暂停' : '播放'

  const RepeatIcon = repeatMode === 'one' ? Repeat1 : Repeat

  return (
    <fieldset className={styles.controls} aria-label="播放控制">
      <button
        type="button"
        className={`${styles.iconButton} ${shuffleEnabled ? styles.iconButtonActive : ''}`}
        aria-label={shuffleEnabled ? '关闭随机播放' : '开启随机播放'}
        aria-pressed={shuffleEnabled}
        disabled={disabled}
        data-testid="shuffle-button"
        onClick={onToggleShuffle}
      >
        <Shuffle size={16} aria-hidden />
      </button>

      <button
        type="button"
        className={styles.iconButton}
        aria-label="上一首"
        disabled={disabled || !hasPrev}
        data-testid="prev-button"
        onClick={onPrev}
      >
        <SkipBack size={20} aria-hidden />
      </button>

      <button
        type="button"
        className={styles.playButton}
        aria-label={playLabel}
        disabled={disabled}
        data-testid="play-pause-button"
        onClick={onToggle}
      >
        {playing ? (
          <Pause size={22} aria-hidden fill="currentColor" />
        ) : (
          <Play size={22} aria-hidden fill="currentColor" />
        )}
      </button>

      <button
        type="button"
        className={styles.iconButton}
        aria-label="下一首"
        disabled={disabled || !hasNext}
        data-testid="next-button"
        onClick={onNext}
      >
        <SkipForward size={20} aria-hidden />
      </button>

      <button
        type="button"
        className={`${styles.iconButton} ${repeatMode !== 'off' ? styles.iconButtonActive : ''}`}
        aria-label={
          repeatMode === 'off'
            ? '循环：关闭'
            : repeatMode === 'all'
              ? '循环：列表'
              : '循环：单曲'
        }
        disabled={disabled}
        data-testid="repeat-button"
        onClick={onCycleRepeat}
      >
        <RepeatIcon size={16} aria-hidden />
      </button>
    </fieldset>
  )
}
