import { Music2 } from 'lucide-react'
import { useState } from 'react'

import styles from './PlayerBar.module.css'

export type CoverArtProps = {
  /** 曲目标题，用于 alt / 空态。 */
  title?: string | null
  /** 真实封面 URL；空则直接显示图标。 */
  src?: string | null
  /** 是否正在播放（触发旋转）。 */
  spinning?: boolean
  /** 迷你模式缩小封面。 */
  mini?: boolean
}

/**
 * 封面方图：有 src 时加载图片，失败/无图时降级为 Music2 图标。
 *
 * @param props 组件属性
 * @returns 封面节点
 */
export function CoverArt({
  title,
  src = null,
  spinning = false,
  mini = false,
}: CoverArtProps) {
  // 记录失败过的 src；换源后自动恢复尝试
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const showImage = Boolean(src) && failedSrc !== src
  const className = [
    styles.cover,
    mini ? styles.coverMini : '',
    spinning && !showImage ? styles.coverSpinning : '',
    showImage ? styles.coverHasImage : '',
  ]
    .filter(Boolean)
    .join(' ')

  return (
    <div
      className={className}
      aria-hidden
      title={title ?? undefined}
      data-testid="cover-art"
      data-has-image={showImage ? 'true' : 'false'}
    >
      {showImage ? (
        <img
          className={styles.coverImg}
          src={src ?? undefined}
          alt=""
          loading="lazy"
          decoding="async"
          data-testid="cover-art-img"
          onError={() => {
            setFailedSrc(src)
          }}
        />
      ) : (
        <Music2
          size={mini ? 18 : 22}
          strokeWidth={1.75}
          data-testid="cover-art-fallback"
        />
      )}
    </div>
  )
}
