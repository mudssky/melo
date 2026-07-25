import { useId } from 'react'

import { formatTime } from './formatTime'
import styles from './PlayerBar.module.css'

type SeekBarProps = {
  /** 当前展示进度（秒） */
  position: number
  /** 曲目时长（秒） */
  duration: number
  /** 是否禁用（断连等） */
  disabled?: boolean
  /** 拖拽中实时回调（本地预览） */
  onPreview: (seconds: number) => void
  /** 松手/键盘提交 seek */
  onCommit: (seconds: number) => void
}

/**
 * 进度条：拖拽预览，松手 commit；←/→ 步进 5 秒。
 *
 * @param props 组件属性
 * @returns SeekBar 节点
 */
export function SeekBar({
  position,
  duration,
  disabled = false,
  onPreview,
  onCommit,
}: SeekBarProps) {
  const labelId = useId()
  const max = duration > 0 ? duration : 0
  const value = max > 0 ? Math.min(Math.max(0, position), max) : 0
  const canSeek = !disabled && max > 0

  /**
   * 统一解析 range 输入值。
   *
   * @param raw 事件 target value
   * @returns 秒数
   */
  const parseValue = (raw: string): number => {
    const next = Number(raw)
    if (!Number.isFinite(next)) {
      return 0
    }
    return Math.min(Math.max(0, next), max || 0)
  }

  return (
    <div className={styles.seekBlock}>
      <span className={styles.time} data-testid="seek-position">
        {formatTime(value)}
      </span>
      <input
        id={labelId}
        className={styles.seekRange}
        type="range"
        min={0}
        max={max || 0}
        step={0.1}
        value={value}
        disabled={!canSeek}
        aria-label="播放进度"
        aria-valuemin={0}
        aria-valuemax={max || 0}
        aria-valuenow={value}
        aria-valuetext={`${formatTime(value)} / ${formatTime(max)}`}
        data-testid="seek-bar"
        onChange={(event) => {
          if (!canSeek) {
            return
          }
          onPreview(parseValue(event.currentTarget.value))
        }}
        onMouseUp={(event) => {
          if (!canSeek) {
            return
          }
          onCommit(parseValue(event.currentTarget.value))
        }}
        onTouchEnd={(event) => {
          if (!canSeek) {
            return
          }
          onCommit(parseValue(event.currentTarget.value))
        }}
        onKeyUp={(event) => {
          if (!canSeek) {
            return
          }
          if (event.key === 'ArrowLeft' || event.key === 'ArrowRight') {
            const delta = event.key === 'ArrowLeft' ? -5 : 5
            onCommit(Math.min(Math.max(0, value + delta), max))
          }
        }}
        onBlur={(event) => {
          // 键盘调节后失焦时确保提交最终值
          if (!canSeek) {
            return
          }
          onCommit(parseValue(event.currentTarget.value))
        }}
      />
      <span className={styles.time} data-testid="seek-duration">
        {formatTime(max)}
      </span>
    </div>
  )
}
