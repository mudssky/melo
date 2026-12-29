import { useId } from 'react'

interface BrandMarkProps {
  /** 渲染边长（像素），默认 24，用于侧边栏与登录页品牌徽标 */
  size?: number
  className?: string
}

/**
 * Melo 品牌矢量标识（双音连符 M × 银灰监听器材 Studio Silver）。
 *
 * 设计意图：
 * - 与 `apps/web/public/icon.svg` 及桌面端 App Icon 保持单一视觉语言；
 * - 使用 `useId()` 为渐变定义生成实例唯一 ID，避免同页渲染多个徽标时发生 SVG `<defs>` ID 冲突。
 *
 * # 参数
 * - `size`：图标宽高像素值，默认 `24`
 * - `className`：附加样式类名
 *
 * # 返回值
 * - `JSX.Element`
 */
export function BrandMark({ size = 24, className }: BrandMarkProps) {
  const uid = useId().replace(/:/g, '')
  const bgId = `melo-brand-bg-${uid}`
  const inkId = `melo-brand-ink-${uid}`
  const sheenId = `melo-brand-sheen-${uid}`

  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      width={size}
      height={size}
      viewBox="0 0 512 512"
      className={className}
      aria-hidden="true"
    >
      <defs>
        <linearGradient id={bgId} x1="0%" y1="0%" x2="100%" y2="100%">
          <stop offset="0%" stopColor="#f1f3f6" />
          <stop offset="52%" stopColor="#dce0e6" />
          <stop offset="100%" stopColor="#c5cbd4" />
        </linearGradient>
        <linearGradient id={inkId} x1="15%" y1="10%" x2="85%" y2="90%">
          <stop offset="0%" stopColor="#242830" />
          <stop offset="50%" stopColor="#15181e" />
          <stop offset="100%" stopColor="#0e1014" />
        </linearGradient>
        <radialGradient id={sheenId} cx="30%" cy="14%" r="72%">
          <stop offset="0%" stopColor="#ffffff" stopOpacity="0.65" />
          <stop offset="100%" stopColor="#ffffff" stopOpacity="0" />
        </radialGradient>
      </defs>

      <rect
        x="10"
        y="10"
        width="492"
        height="492"
        rx="112"
        fill={`url(#${bgId})`}
      />
      <rect
        x="10"
        y="10"
        width="492"
        height="492"
        rx="112"
        fill={`url(#${sheenId})`}
      />
      <rect
        x="12"
        y="12"
        width="488"
        height="488"
        rx="110"
        fill="none"
        stroke="rgba(255, 255, 255, 0.9)"
        strokeWidth="6"
      />
      <rect
        x="10"
        y="10"
        width="492"
        height="492"
        rx="112"
        fill="none"
        stroke="rgba(22, 24, 28, 0.16)"
        strokeWidth="4"
      />

      <g transform="translate(256 256) scale(1.06) translate(-256 -256)">
        <path
          d="M 164 338 L 164 156 C 164 142, 178 135, 190 144 L 256 202 L 322 144 C 334 135, 348 142, 348 156 L 348 318"
          fill="none"
          stroke={`url(#${inkId})`}
          strokeWidth="34"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
        <path
          d="M 184 202 L 256 260 L 328 202"
          fill="none"
          stroke="#c88329"
          strokeWidth="18"
          strokeLinecap="round"
          strokeLinejoin="round"
          opacity="0.92"
        />
        <ellipse
          cx="136"
          cy="344"
          rx="46"
          ry="34"
          transform="rotate(-22 136 344)"
          fill={`url(#${inkId})`}
        />
        <ellipse
          cx="320"
          cy="328"
          rx="46"
          ry="34"
          transform="rotate(-22 320 328)"
          fill="#c88329"
        />
      </g>
    </svg>
  )
}
