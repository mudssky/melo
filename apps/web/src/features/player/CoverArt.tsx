import { Music2 } from 'lucide-react'

import styles from './PlayerBar.module.css'

type CoverArtProps = {
  /** 曲目标题，用于 alt / 空态 */
  title?: string | null
  /** 是否正在播放（触发旋转） */
  spinning?: boolean
  /** 迷你模式缩小封面 */
  mini?: boolean
}

/**
 * 封面方图：无真实 artwork URL 时用占位图标；playing 时轻旋转。
 *
 * @param props 组件属性
 * @returns 封面节点
 */
export function CoverArt({
  title,
  spinning = false,
  mini = false,
}: CoverArtProps) {
  const className = [
    styles.cover,
    mini ? styles.coverMini : '',
    spinning ? styles.coverSpinning : '',
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <div
      className={className}
      aria-hidden
      title={title ?? undefined}
      data-testid="cover-art"
    >
      <Music2 size={mini ? 18 : 22} strokeWidth={1.75} />
    </div>
  )
}
