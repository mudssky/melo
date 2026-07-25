import { Volume2, VolumeX } from 'lucide-react'

import styles from './PlayerBar.module.css'

type VolumeControlProps = {
  /** 音量 0–100 */
  volume: number
  /** 是否静音 */
  muted: boolean
  /** 是否禁用 */
  disabled?: boolean
  /** 音量变化（拖动/键盘） */
  onVolume: (value: number) => void
  /** 静音切换 */
  onToggleMute: () => void
}

/**
 * 音量滑杆 + 静音按钮。
 *
 * @param props 组件属性
 * @returns VolumeControl 节点
 */
export function VolumeControl({
  volume,
  muted,
  disabled = false,
  onVolume,
  onToggleMute,
}: VolumeControlProps) {
  const display = muted ? 0 : volume

  return (
    <div className={styles.volumeBlock}>
      <button
        type="button"
        className={styles.iconButton}
        aria-label={muted ? '取消静音' : '静音'}
        disabled={disabled}
        data-testid="mute-button"
        onClick={onToggleMute}
      >
        {muted || volume === 0 ? (
          <VolumeX size={18} aria-hidden />
        ) : (
          <Volume2 size={18} aria-hidden />
        )}
      </button>
      <input
        className={styles.volumeRange}
        type="range"
        min={0}
        max={100}
        step={1}
        value={display}
        disabled={disabled}
        aria-label="音量"
        aria-valuemin={0}
        aria-valuemax={100}
        aria-valuenow={display}
        data-testid="volume-bar"
        onChange={(event) => {
          onVolume(Number(event.currentTarget.value))
        }}
      />
    </div>
  )
}
