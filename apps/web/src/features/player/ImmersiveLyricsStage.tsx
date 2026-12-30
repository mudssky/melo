import { AnimatePresence, m } from 'motion/react'
import { memo, type ReactNode, type RefObject } from 'react'
import { MOTION_DURATION, MOTION_EASE } from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import type { RichLyricLine } from '../../lib/lyrics'
import { AnimatedLyricLine } from './AnimatedLyricLine'
import type {
  PlayerLyricsAlign,
  PlayerLyricsMotion,
  PlayerSkinId,
} from './playerSkinStore'
import type { PlayableTrack } from './playerStore'
import type { ImmersiveTheme } from './resolveImmersiveTheme'

interface ImmersiveLyricsStageProps {
  skinId: PlayerSkinId
  current: PlayableTrack | null
  trackAnimKey: string
  preferenceControlsNode: ReactNode
  lyricsFontFamily: string | null
  lyricsFontSize: number
  lyricsMotion: PlayerLyricsMotion
  lyricsBlur: number
  timedLines: RichLyricLine[]
  plainLyrics?: string | null
  activeLyricIdx: number
  activeLineRef: RefObject<HTMLButtonElement | null>
  isPlaying: boolean
  liveRafActive: boolean
  onSeekTo: (seconds: number) => void
  theme: ImmersiveTheme
}

interface LyricRowItemProps {
  line: RichLyricLine
  active: boolean
  /** 归一化距离档位（0..=4），避免远端歌词行因 `activeLyricIdx` 移动产生无意义的样式重渲染。 */
  clampedDistance: number
  lyricsBlur: number
  lyricsMotion: PlayerLyricsMotion
  lyricsFontStack: string | undefined
  lyricsFontSize: number
  activeLyricsWeight: number
  inactiveLyricsWeight: number
  effectiveLyricsAlign: PlayerLyricsAlign
  accentColor: string
  fgPrimary: string
  fgSecondary: string
  fgMuted: string
  isPlaying: boolean
  liveRafActive: boolean
  activeLineRef: RefObject<HTMLButtonElement | null>
  onSeekTo: (seconds: number) => void
}

/**
 * 记忆化单行歌词条目：
 * 只有当本行的激活态、景深距离档位（0..4）或排版主题实际变化时才重新渲染，
 * 避免切行时把整首几十上百行带 CSS blur 的非激活歌词全部重绘一遍。
 */
const LyricRowItem = memo(function LyricRowItem({
  line,
  active,
  clampedDistance,
  lyricsBlur,
  lyricsMotion,
  lyricsFontStack,
  lyricsFontSize,
  activeLyricsWeight,
  inactiveLyricsWeight,
  effectiveLyricsAlign,
  accentColor,
  fgPrimary,
  fgSecondary,
  fgMuted,
  isPlaying,
  liveRafActive,
  activeLineRef,
  onSeekTo,
}: LyricRowItemProps) {
  const blurPx =
    active || lyricsBlur <= 0
      ? 0
      : Math.min(
          lyricsBlur,
          lyricsBlur * (0.55 + Math.min(clampedDistance, 3) * 0.15),
        )
  const activeScale = active ? (lyricsMotion === 'simple' ? 1.12 : 1.2) : 1

  return (
    <button
      ref={active ? activeLineRef : null}
      type="button"
      onClick={() => onSeekTo(line.timestampSeconds)}
      className={`group flex w-full min-w-0 items-center gap-3 pr-1 transition-[transform,filter,opacity] duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] ${
        effectiveLyricsAlign === 'center'
          ? 'justify-center text-center'
          : 'justify-between text-left'
      }`}
      style={{
        fontFamily: lyricsFontStack,
        fontSize: `${lyricsFontSize}px`,
        fontWeight: active ? activeLyricsWeight : inactiveLyricsWeight,
        transformOrigin:
          effectiveLyricsAlign === 'center' ? 'center center' : 'left center',
        transform: `scale(${activeScale})`,
        opacity: active ? 1 : Math.max(0.5, 0.86 - clampedDistance * 0.08),
        filter: blurPx > 0 ? `blur(${blurPx.toFixed(1)}px)` : undefined,
      }}
    >
      <div
        className={`min-w-0 ${
          effectiveLyricsAlign === 'center' ? 'max-w-[84%]' : 'max-w-[82%]'
        }`}
      >
        <AnimatedLyricLine
          line={line}
          active={active}
          enableLiveRaf={active && liveRafActive}
          isPlaying={isPlaying}
          motion={lyricsMotion}
          accentColor={accentColor}
          unplayedColor={fgPrimary}
          inactiveColor={fgMuted}
          translationColor={fgSecondary}
          align={effectiveLyricsAlign}
        />
      </div>
      {effectiveLyricsAlign === 'left' && (
        <span
          className="font-mono-num shrink-0 whitespace-nowrap text-[11px] opacity-0 transition group-hover:opacity-100"
          style={{ color: fgSecondary }}
        >
          ▶ {formatDuration(line.timestampSeconds)}
        </span>
      )}
    </button>
  )
})

/**
 * 沉浸播放页右栏 / 全幅歌词舞台：
 * - 顶部呈现当前曲目标题、艺人专辑副标题（流动歌词皮肤下附带居中偏好控件）；
 * - 主体渲染带时间轴高亮、逐字动效、景深模糊与点击定位跳转的歌词滚动列表；
 * - 使用 `React.memo` 隔离非激活歌词行，60fps 逐字动画仅下沉到当前激活单行内部。
 */
export const ImmersiveLyricsStage = memo(function ImmersiveLyricsStage({
  skinId,
  current,
  trackAnimKey,
  preferenceControlsNode,
  lyricsFontFamily,
  lyricsFontSize,
  lyricsMotion,
  lyricsBlur,
  timedLines,
  plainLyrics,
  activeLyricIdx,
  activeLineRef,
  isPlaying,
  liveRafActive,
  onSeekTo,
  theme,
}: ImmersiveLyricsStageProps) {
  const {
    effectiveLyricsAlign,
    lyricsFontStack,
    activeLyricsWeight,
    inactiveLyricsWeight,
    accentColor,
    fgPrimary,
    fgSecondary,
    fgMuted,
  } = theme

  return (
    <div className="flex h-[430px] max-h-[62vh] min-w-0 flex-col">
      <div
        className={`shrink-0 pb-4 ${
          effectiveLyricsAlign === 'center' ? 'text-center' : 'text-left'
        }`}
      >
        <AnimatePresence mode="wait" initial={false}>
          <m.div
            key={trackAnimKey}
            initial={{ opacity: 0, y: 6 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -5 }}
            transition={{
              duration: MOTION_DURATION.fast,
              ease: MOTION_EASE,
            }}
          >
            <h2
              className="max-w-full truncate text-2xl font-semibold"
              style={{ color: fgPrimary }}
            >
              {current?.title ?? '未选择曲目'}
            </h2>
            <p className="mt-1 truncate text-sm" style={{ color: fgSecondary }}>
              {current
                ? `${current.artist || '未知艺人'}${current.album ? ` · ${current.album}` : ''}`
                : '从曲库或歌单点击任意曲目开始播放'}
            </p>
          </m.div>
        </AnimatePresence>
        {/* 流动歌词皮肤无左侧封面，轻量居中置于艺人副标题下方 */}
        {skinId === 'lyric-cinema' && preferenceControlsNode && (
          <div className="mt-2.5 flex justify-center">
            {preferenceControlsNode}
          </div>
        )}
      </div>

      <div
        data-lyrics-font-family={lyricsFontFamily ?? 'default'}
        className="lyrics-mask flex-1 space-y-4 overflow-x-hidden overflow-y-auto py-3 pr-2"
      >
        {timedLines.length > 0 ? (
          timedLines.map((line, idx) => {
            const active = idx === activeLyricIdx
            const clampedDistance = Math.min(4, Math.abs(idx - activeLyricIdx))

            return (
              <LyricRowItem
                key={`${line.timestampSeconds}-${line.text}`}
                line={line}
                active={active}
                clampedDistance={clampedDistance}
                lyricsBlur={lyricsBlur}
                lyricsMotion={lyricsMotion}
                lyricsFontStack={lyricsFontStack}
                lyricsFontSize={lyricsFontSize}
                activeLyricsWeight={activeLyricsWeight}
                inactiveLyricsWeight={inactiveLyricsWeight}
                effectiveLyricsAlign={effectiveLyricsAlign}
                accentColor={accentColor}
                fgPrimary={fgPrimary}
                fgSecondary={fgSecondary}
                fgMuted={fgMuted}
                isPlaying={isPlaying}
                liveRafActive={liveRafActive}
                activeLineRef={activeLineRef}
                onSeekTo={onSeekTo}
              />
            )
          })
        ) : plainLyrics ? (
          <div
            className={`space-y-2.5 leading-relaxed whitespace-pre-wrap ${
              effectiveLyricsAlign === 'center' ? 'text-center' : 'text-left'
            }`}
            style={{
              color: fgSecondary,
              fontFamily: lyricsFontStack,
              fontSize: `${Math.max(13, lyricsFontSize - 2)}px`,
              fontWeight: inactiveLyricsWeight,
            }}
          >
            {plainLyrics}
          </div>
        ) : (
          <div
            className={`py-12 text-sm ${
              effectiveLyricsAlign === 'center' ? 'text-center' : 'text-left'
            }`}
            style={{ color: fgMuted }}
          >
            当前曲目暂无歌词，可点击下方「编辑歌曲信息」或前往插件中心搜索补全。
          </div>
        )}
      </div>
    </div>
  )
})
