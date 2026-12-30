import { Disc3 } from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import { memo, type ReactNode } from 'react'
import { buildSongArtworkUrl } from '../../api/client'
import {
  MOTION_EASE,
  MOTION_SPRING_GENTLE,
} from '../../components/MotionPrimitives'
import type { CoverPalette } from './coverPalette'
import type { PlayerSkinId } from './playerSkinStore'
import type { PlayableTrack } from './playerStore'
import type { ImmersiveTheme } from './resolveImmersiveTheme'

interface ImmersiveArtworkStageProps {
  skinId: PlayerSkinId
  current: PlayableTrack | null
  trackAnimKey: string
  hasCoverImg: boolean
  onCoverImgError: (songId: number) => void
  isPlaying: boolean
  tonearmEngaged: boolean
  tonearmAngle: number
  palette: CoverPalette
  theme: ImmersiveTheme
  preferenceControlsNode: ReactNode
}

/**
 * 沉浸播放页左栏视觉舞台：
 * - 根据当前皮肤在「经典黑胶唱机 + 金属唱针」、「复古双卷轴磁带机」与「流光方封」之间平滑切换；
 * - 下方承接红心/半星评分/足迹控件，稳住左栏视觉重心。
 */
export const ImmersiveArtworkStage = memo(function ImmersiveArtworkStage({
  skinId,
  current,
  trackAnimKey,
  hasCoverImg,
  onCoverImgError,
  isPlaying,
  tonearmEngaged,
  tonearmAngle,
  palette,
  theme,
  preferenceControlsNode,
}: ImmersiveArtworkStageProps) {
  const [pR, pG, pB] = palette.primary
  const {
    isLightSurface,
    accentColor,
    fallbackCoverStyle,
    vinylDiscStyle,
    vinylStaticSheenStyle,
  } = theme

  return (
    <div className="flex flex-col items-center">
      <AnimatePresence mode="wait" initial={false}>
        {skinId === 'classic-vinyl' ? (
          /* 皮肤 1：经典唱机（大尺寸圆角机身 + 盘心略左偏留出唱臂空间 + 宽环无孔彩胶 + 阻尼落盘微晃金属唱针） */
          <m.div
            key="skin-classic-vinyl"
            initial={{ opacity: 0, scale: 0.95 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.96 }}
            transition={{ duration: 0.22, ease: MOTION_EASE }}
            className="relative h-[304px] w-[304px] rounded-[36px] border md:h-[384px] md:w-[384px]"
            style={{
              background: isLightSurface
                ? 'rgba(255, 255, 255, 0.92)'
                : 'rgba(24, 28, 36, 0.84)',
              borderColor: isLightSurface
                ? 'rgba(255, 255, 255, 0.96)'
                : 'rgba(255, 255, 255, 0.14)',
              boxShadow: isLightSurface
                ? `0 26px 56px -18px rgba(${pR}, ${pG}, ${pB}, 0.32), 0 3px 12px rgba(15, 23, 42, 0.06)`
                : '0 26px 58px -16px rgba(0, 0, 0, 0.62)',
              backdropFilter: 'blur(20px)',
            }}
          >
            {/* 浅斜坡温润唱片盘托（柔和浅碟弧面，避免生硬深坑感） */}
            <div
              className="absolute top-1/2 left-[45.83%] flex h-[84.9%] w-[84.9%] -translate-x-1/2 -translate-y-1/2 items-center justify-center rounded-full"
              style={{
                background: isLightSurface
                  ? 'radial-gradient(circle at 46% 44%, rgba(255, 255, 255, 0.96) 0%, rgba(244, 247, 252, 0.88) 72%, rgba(232, 237, 246, 0.72) 92%, rgba(255, 255, 255, 0.94) 100%)'
                  : 'radial-gradient(circle at 46% 44%, rgba(30, 35, 44, 0.78) 0%, rgba(19, 23, 30, 0.84) 80%, rgba(255, 255, 255, 0.05) 100%)',
                boxShadow: isLightSurface
                  ? 'inset 0 1px 3px rgba(15, 23, 42, 0.045), inset 0 -1px 2px rgba(255, 255, 255, 0.9), 0 0 0 1px rgba(15, 23, 42, 0.03)'
                  : 'inset 0 1px 4px rgba(0, 0, 0, 0.34), 0 0 0 1px rgba(255, 255, 255, 0.06)',
              }}
            >
              {/* 宽环无黑孔旋转深色宝石彩胶圆盘（中央封面占 57%，外环留出宽阔饱满的彩胶音轨） */}
              <div className="relative flex h-[92.6%] w-[92.6%] items-center justify-center rounded-full">
                <div
                  className={`relative flex h-full w-full items-center justify-center rounded-full vinyl-spin ${
                    isPlaying ? '' : 'vinyl-spin-paused'
                  }`}
                  style={vinylDiscStyle}
                >
                  <div
                    className="relative flex h-[57%] w-[57%] items-center justify-center overflow-hidden rounded-full"
                    style={{
                      ...fallbackCoverStyle,
                      boxShadow: isLightSurface
                        ? '0 0 0 6px rgba(255, 255, 255, 0.24), 0 6px 18px rgba(0, 0, 0, 0.28)'
                        : '0 0 0 5px rgba(255, 255, 255, 0.12), 0 6px 18px rgba(0, 0, 0, 0.44)',
                    }}
                  >
                    <AnimatePresence mode="popLayout" initial={false}>
                      <m.div
                        key={trackAnimKey}
                        initial={{ opacity: 0, scale: 0.94 }}
                        animate={{ opacity: 1, scale: 1 }}
                        exit={{ opacity: 0, scale: 1.03 }}
                        transition={{
                          duration: 0.28,
                          ease: MOTION_EASE,
                        }}
                        className="absolute inset-0 flex items-center justify-center"
                      >
                        {hasCoverImg && current ? (
                          <img
                            src={buildSongArtworkUrl(current.id, 'full')}
                            alt={current.title}
                            onError={() => onCoverImgError(current.id)}
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <div className="flex flex-col items-center justify-center gap-1 text-white/90">
                            <Disc3 className="h-11 w-11 opacity-85" />
                          </div>
                        )}
                      </m.div>
                    </AnimatePresence>
                  </div>
                </div>
                {/* 固定光源斜向拉丝高光扇面（仅覆盖外圈彩胶，中央封面区通过 mask 镂空保持通透锐利） */}
                <div
                  aria-hidden="true"
                  className="pointer-events-none absolute inset-0 rounded-full"
                  style={{
                    ...vinylStaticSheenStyle,
                    WebkitMaskImage:
                      'radial-gradient(circle at center, transparent 0%, transparent 56.5%, #000 58%, #000 100%)',
                    maskImage:
                      'radial-gradient(circle at center, transparent 0%, transparent 56.5%, #000 58%, #000 100%)',
                  }}
                />
              </div>
            </div>

            {/* 与机身同坐标系的金属唱针层（900ms 阻尼落盘 + 随进度沿纹路推进 + 播放态自然微晃） */}
            <svg
              viewBox="0 0 384 384"
              aria-hidden="true"
              className="pointer-events-none absolute inset-0 h-full w-full overflow-visible"
            >
              <defs>
                <linearGradient
                  id="melo-tonearm-metal"
                  x1="0%"
                  y1="0%"
                  x2="100%"
                  y2="0%"
                >
                  <stop offset="0%" stopColor="#94a3b8" />
                  <stop offset="45%" stopColor="#f8fafc" />
                  <stop offset="100%" stopColor="#64748b" />
                </linearGradient>
              </defs>

              {/* 右上角唱臂转轴底座凹槽 */}
              <rect
                x="314"
                y="36"
                width="40"
                height="60"
                rx="20"
                fill={
                  isLightSurface
                    ? 'rgba(15, 23, 42, 0.04)'
                    : 'rgba(255, 255, 255, 0.05)'
                }
              />

              {/* 外层：阻尼落盘 / 抬起与随进度缓慢推进 */}
              <g
                style={{
                  transformOrigin: '334px 62px',
                  transform: `rotate(${tonearmAngle.toFixed(2)}deg)`,
                  transition: 'transform 900ms cubic-bezier(0.22, 1, 0.36, 1)',
                  filter: 'drop-shadow(0 6px 10px rgba(15, 23, 42, 0.16))',
                }}
              >
                {/* 内层：播放时模拟黑胶偏心的轻柔自然微晃 */}
                <g
                  className={tonearmEngaged ? 'melo-tonearm-sway' : undefined}
                  style={{ transformOrigin: '334px 62px' }}
                >
                  {/* 顶部配重螺杆与拉丝配重圆柱（微微探出顶边） */}
                  <rect
                    x="331.5"
                    y="-4"
                    width="5"
                    height="56"
                    rx="2.5"
                    fill="url(#melo-tonearm-metal)"
                  />
                  <rect
                    x="321"
                    y="4"
                    width="26"
                    height="18"
                    rx="3"
                    fill="url(#melo-tonearm-metal)"
                  />
                  <line
                    x1="322"
                    y1="13"
                    x2="346"
                    y2="13"
                    stroke="rgba(15, 23, 42, 0.18)"
                    strokeWidth="1"
                  />

                  {/* 优雅长弧形金属唱臂 */}
                  <path
                    d="M334 66 L334 218 Q334 238 314 252"
                    fill="none"
                    stroke="url(#melo-tonearm-metal)"
                    strokeWidth="5"
                    strokeLinecap="round"
                  />

                  {/* 白色陶瓷感唱头与纤细唱针（精准落于彩胶外环纹路之上） */}
                  <g transform="translate(310 254) rotate(44)">
                    <rect
                      x="-9.5"
                      y="-15"
                      width="19"
                      height="30"
                      rx="9.5"
                      fill={isLightSurface ? '#ffffff' : '#e2e8f0'}
                      stroke="#cbd5e1"
                      strokeWidth="1.2"
                    />
                    <circle
                      cx="0"
                      cy="3"
                      r="3.8"
                      fill="none"
                      stroke="#cbd5e1"
                      strokeWidth="1.1"
                    />
                    <line
                      x1="7.5"
                      y1="11"
                      x2="17"
                      y2="23"
                      stroke="#94a3b8"
                      strokeWidth="2"
                      strokeLinecap="round"
                    />
                  </g>

                  {/* 圆形金属转轴座 */}
                  <circle
                    cx="334"
                    cy="62"
                    r="16.5"
                    fill={isLightSurface ? '#ffffff' : '#cbd5e1'}
                    stroke="#cbd5e1"
                    strokeWidth="1.3"
                  />
                  <circle
                    cx="334"
                    cy="62"
                    r="9.5"
                    fill={isLightSurface ? '#f1f5f9' : '#94a3b8'}
                    stroke="#e2e8f0"
                    strokeWidth="1.1"
                  />
                </g>
              </g>
            </svg>
          </m.div>
        ) : skinId === 'retro-tape' ? (
          /* 皮肤 4：复古双卷轴磁带机（自带旋转齿轮动效） */
          <m.div
            key="skin-retro-tape"
            initial={{ opacity: 0, scale: 0.95 }}
            animate={{ opacity: 1, scale: 1 }}
            exit={{ opacity: 0, scale: 0.96 }}
            transition={{ duration: 0.22, ease: MOTION_EASE }}
            className="relative flex h-56 w-80 flex-col justify-between rounded-2xl border p-4 shadow-2xl md:h-60 md:w-[336px]"
            style={{
              background:
                'linear-gradient(155deg, #322923 0%, #201a16 65%, #16120f 100%)',
              borderColor: 'rgba(240, 168, 88, 0.28)',
            }}
          >
            <div className="rounded-lg bg-[#f3eadc] px-3 py-2 text-[#2b221a] shadow-inner">
              <div className="flex items-center justify-between text-[10px] font-semibold tracking-wider uppercase opacity-65">
                <span>MELO HIGH-BIAS C-90</span>
                <span>SIDE A</span>
              </div>
              <div className="mt-0.5 truncate text-sm font-bold">
                {current?.title ?? 'Melo Cassette'}
              </div>
            </div>

            {/* 双卷轴透视窗 */}
            <div className="flex items-center justify-around rounded-xl border border-white/10 bg-[#120e0c] px-5 py-4 shadow-inner">
              {['left', 'right'].map((reel) => (
                <div
                  key={reel}
                  className={`flex h-14 w-14 items-center justify-center rounded-full border-4 border-[#e2c6a1]/70 bg-[#231d19] vinyl-spin ${
                    isPlaying ? '' : 'vinyl-spin-paused'
                  }`}
                >
                  <div className="h-5 w-5 rounded-full border-2 border-dashed border-[#f0a858]" />
                </div>
              ))}
            </div>

            <div className="flex items-center justify-between px-1 font-mono-num text-[10px] text-[#e2c6a1]/70">
              <span>STEREO HI-FI</span>
              <span>{isPlaying ? '● PLAY' : '❚❚ PAUSE'}</span>
            </div>
          </m.div>
        ) : (
          /* 皮肤 2：流光方封（大圆角封面 + 播放舒展/暂停微收 + 主色柔光底影） */
          <m.div
            key="skin-cover-glow"
            initial={{ opacity: 0, scale: 0.94 }}
            animate={{
              opacity: 1,
              scale: isPlaying ? 1 : 0.94,
            }}
            exit={{ opacity: 0, scale: 0.95 }}
            transition={MOTION_SPRING_GENTLE}
            className="relative flex h-64 w-64 items-center justify-center overflow-hidden rounded-2xl border shadow-2xl transition-shadow duration-500 md:h-[320px] md:w-[320px]"
            style={{
              ...fallbackCoverStyle,
              borderColor: isLightSurface
                ? 'rgba(255, 255, 255, 0.7)'
                : 'rgba(255, 255, 255, 0.14)',
              boxShadow: isPlaying
                ? `0 28px 66px -12px ${accentColor}66`
                : `0 14px 32px -10px ${accentColor}30`,
            }}
          >
            <AnimatePresence mode="popLayout" initial={false}>
              <m.div
                key={trackAnimKey}
                initial={{ opacity: 0, scale: 0.96 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 1.03 }}
                transition={{ duration: 0.28, ease: MOTION_EASE }}
                className="absolute inset-0 flex items-center justify-center"
              >
                {hasCoverImg && current ? (
                  <img
                    src={buildSongArtworkUrl(current.id, 'full')}
                    alt={current.title}
                    onError={() => onCoverImgError(current.id)}
                    className="h-full w-full object-cover"
                  />
                ) : (
                  <div className="relative flex h-full w-full flex-col items-center justify-center gap-3 text-white/90">
                    <div className="pointer-events-none absolute h-44 w-44 rounded-full border border-white/25" />
                    <div className="pointer-events-none absolute h-28 w-28 rounded-full border border-white/30" />
                    <Disc3 className="h-14 w-14 opacity-90 drop-shadow-sm" />
                    <span className="max-w-[75%] truncate text-xs font-medium tracking-wide text-white/85">
                      {current?.album?.trim() ||
                        current?.artist?.trim() ||
                        'Melo Audio'}
                    </span>
                  </div>
                )}
              </m.div>
            </AnimatePresence>
          </m.div>
        )}
      </AnimatePresence>
      {/* 红心与半星评分轻透置于封面/唱机正下方，稳住左侧重心并释放歌词标题空间 */}
      {preferenceControlsNode && (
        <div className="mt-4">{preferenceControlsNode}</div>
      )}
    </div>
  )
})
