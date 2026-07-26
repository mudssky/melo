import { Pause, Play, SkipBack, SkipForward } from 'lucide-react'

import styles from './PlayerBar.module.css'

type ControlsProps = {
  /** 当前 playback_state（playing / paused） */
  playbackState: string
  /** 是否禁用整组控件 */
  disabled?: boolean
  /** 是否有上一首 */
  hasPrev?: boolean
  /** 是否有下一首 */
  hasNext?: boolean
  onToggle: () => void
  onPrev: () => void
  onNext: () => void
}

/**
 * 播放主控件：仅上一首 / 播放暂停 / 下一首。
 * 列表/单曲/随机循环在右侧单按钮；出声方式在设置页。
 *
 * @param props 组件属性
 * @returns Controls 节点
 */
export function Controls({
  playbackState,
  disabled = false,
  hasPrev = true,
  hasNext = true,
  onToggle,
  onPrev,
  onNext,
}: ControlsProps) {
  const playing = playbackState === 'playing'
  const playLabel = playing ? '暂停' : '播放'

  return (
    <fieldset className={styles.controls} aria-label="播放控制">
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
    </fieldset>
  )
}
