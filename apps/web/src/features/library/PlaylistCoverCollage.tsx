import { Folder, ListMusic, Sparkles } from 'lucide-react'
import { memo, useState } from 'react'
import { buildSongArtworkUrl } from '../../api/client'
import { coverFallbackGradient } from '../../lib/format'

interface CollageTileProps {
  src: string
  alt: string
  onFail: () => void
  className?: string
}

/**
 * 拼贴中的单张懒加载封面块：异步解码 + 平滑淡入，失败时回调上层触发自适应降级。
 */
const CollageTile = memo(function CollageTile({
  src,
  alt,
  onFail,
  className = '',
}: CollageTileProps) {
  const [loadedSrc, setLoadedSrc] = useState<string | null>(null)
  const isLoaded = loadedSrc === src

  return (
    <div
      className={`relative h-full w-full overflow-hidden ${className}`}
      style={{ background: 'var(--bg-elevated)' }}
    >
      <img
        src={src}
        alt={alt}
        loading="lazy"
        decoding="async"
        onLoad={() => setLoadedSrc(src)}
        onError={onFail}
        className={`h-full w-full object-cover transition-opacity duration-200 ${
          isLoaded ? 'opacity-100' : 'opacity-0'
        }`}
      />
    </div>
  )
})

export interface PlaylistCoverCollageProps {
  /** 歌单名称（用于 alt 文本与无封面时的稳定渐变底色）。 */
  name: string
  /** 歌单类型（无封面时决定占位图标）。 */
  kind: 'static' | 'smart' | 'folder'
  /** 已上传自定义封面的完整 URL；存在且加载成功时优先满幅展示。 */
  customCoverUrl?: string | null
  /** 后端返回的去重代表曲目 ID（最多 4 个）。 */
  coverSongIds?: readonly number[]
  /** 紧凑小图模式（供详情列表 44×44 缩略图使用）。 */
  compact?: boolean
  /** 外层附加类名。 */
  className?: string
}

/**
 * 歌单智能封面拼贴组件：
 * - 优先显示自定义高清大图（`cover_blob_sha256`）；
 * - 无自定义封面时依据可用代表曲目封面数量自适应布局：
 *   - 4 张：经典 2×2 四宫格；
 *   - 3 张：左 1 大图 + 右 2 上下叠图；
 *   - 2 张：左右对半（1×2）；
 *   - 1 张：满幅单图；
 *   - 0 张：克制渐变底 + 歌单类型图标。
 *
 * # 参数
 * - `props`：`PlaylistCoverCollageProps`
 *
 * # 返回值
 * - `JSX.Element`
 */
export const PlaylistCoverCollage = memo(function PlaylistCoverCollage({
  name,
  kind,
  customCoverUrl,
  coverSongIds = [],
  compact = false,
  className = '',
}: PlaylistCoverCollageProps) {
  const [failedUrls, setFailedUrls] = useState<Set<string>>(() => new Set())

  const markFailed = (url: string) => {
    setFailedUrls((prev) => {
      if (prev.has(url)) return prev
      const next = new Set(prev)
      next.add(url)
      return next
    })
  }

  const hasValidCustom =
    customCoverUrl != null &&
    customCoverUrl.length > 0 &&
    !failedUrls.has(customCoverUrl)

  const tileUrls = coverSongIds
    .slice(0, 4)
    .map((id) => buildSongArtworkUrl(id, 'thumb'))
    .filter((url) => !failedUrls.has(url))

  const FallbackIcon =
    kind === 'folder' ? Folder : kind === 'smart' ? Sparkles : ListMusic
  const gapClass = compact ? 'gap-[1px]' : 'gap-[2px]'

  if (hasValidCustom && customCoverUrl) {
    return (
      <div
        data-collage-layout="custom"
        className={`relative overflow-hidden ${className}`}
        style={{ background: 'var(--bg-elevated)' }}
      >
        <CollageTile
          src={customCoverUrl}
          alt={name}
          onFail={() => markFailed(customCoverUrl)}
        />
      </div>
    )
  }

  if (tileUrls.length >= 4) {
    return (
      <div
        data-collage-layout="grid-4"
        className={`grid grid-cols-2 grid-rows-2 overflow-hidden ${gapClass} ${className}`}
        style={{ background: 'var(--bg-canvas)' }}
      >
        {tileUrls.slice(0, 4).map((url, idx) => (
          <CollageTile
            key={url}
            src={url}
            alt={`${name} 封面 ${idx + 1}`}
            onFail={() => markFailed(url)}
          />
        ))}
      </div>
    )
  }

  if (tileUrls.length === 3) {
    return (
      <div
        data-collage-layout="split-3"
        className={`grid grid-cols-2 overflow-hidden ${gapClass} ${className}`}
        style={{ background: 'var(--bg-canvas)' }}
      >
        <CollageTile
          src={tileUrls[0]}
          alt={`${name} 封面 1`}
          onFail={() => markFailed(tileUrls[0])}
        />
        <div className={`grid grid-rows-2 ${gapClass}`}>
          <CollageTile
            src={tileUrls[1]}
            alt={`${name} 封面 2`}
            onFail={() => markFailed(tileUrls[1])}
          />
          <CollageTile
            src={tileUrls[2]}
            alt={`${name} 封面 3`}
            onFail={() => markFailed(tileUrls[2])}
          />
        </div>
      </div>
    )
  }

  if (tileUrls.length === 2) {
    return (
      <div
        data-collage-layout="split-2"
        className={`grid grid-cols-2 overflow-hidden ${gapClass} ${className}`}
        style={{ background: 'var(--bg-canvas)' }}
      >
        <CollageTile
          src={tileUrls[0]}
          alt={`${name} 封面 1`}
          onFail={() => markFailed(tileUrls[0])}
        />
        <CollageTile
          src={tileUrls[1]}
          alt={`${name} 封面 2`}
          onFail={() => markFailed(tileUrls[1])}
        />
      </div>
    )
  }

  if (tileUrls.length === 1) {
    return (
      <div
        data-collage-layout="single"
        className={`relative overflow-hidden ${className}`}
        style={{ background: 'var(--bg-elevated)' }}
      >
        <CollageTile
          src={tileUrls[0]}
          alt={name}
          onFail={() => markFailed(tileUrls[0])}
        />
      </div>
    )
  }

  return (
    <div
      data-collage-layout="fallback"
      className={`relative flex items-center justify-center overflow-hidden text-white ${className}`}
      style={{ background: coverFallbackGradient(name) }}
    >
      <FallbackIcon
        className={
          compact ? 'h-4 w-4 opacity-90' : 'h-10 w-10 stroke-[1.5] opacity-85'
        }
      />
    </div>
  )
})
