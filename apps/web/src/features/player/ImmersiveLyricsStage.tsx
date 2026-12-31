import { LocateFixed, Sparkles, Tag } from 'lucide-react'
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
  showTranslation: boolean
  hasTranslations: boolean
  lyricsOffsetSeconds: number
  userScrolling: boolean
  onUserScrollActivity: () => void
  onResumeAutoScroll: () => void
  onToggleShowTranslation: () => void
  onAdjustLyricsOffset: (deltaSeconds: number) => void
  onResetLyricsOffset: () => void
  onScrapeCurrent?: () => void
  onEditCurrentTags?: () => void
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
  showTranslation: boolean
  lyricsOffsetSeconds: number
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
  showTranslation,
  lyricsOffsetSeconds,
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
  const targetSeekSeconds = Math.max(
    0,
    line.timestampSeconds - lyricsOffsetSeconds,
  )

  return (
    <button
      ref={active ? activeLineRef : null}
      type="button"
      onClick={() => onSeekTo(targetSeekSeconds)}
      className={`group relative flex w-full min-w-0 items-center gap-3 pr-1 transition-[transform,filter,opacity] duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] ${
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
          timeOffsetSeconds={lyricsOffsetSeconds}
          showTranslation={showTranslation}
          motion={lyricsMotion}
          accentColor={accentColor}
          unplayedColor={fgPrimary}
          inactiveColor={fgMuted}
          translationColor={fgSecondary}
          align={effectiveLyricsAlign}
        />
      </div>
      <span
        className={`font-mono-num shrink-0 whitespace-nowrap text-[11px] opacity-0 transition group-hover:opacity-100 ${
          effectiveLyricsAlign === 'center'
            ? 'pointer-events-none absolute top-1/2 right-1 -translate-y-1/2'
            : ''
        }`}
        style={{ color: fgSecondary }}
      >
        ▶ {formatDuration(line.timestampSeconds)}
      </span>
    </button>
  )
})

function formatOffsetLabel(offsetSeconds: number): string {
  if (Math.abs(offsetSeconds) < 0.01) return '0s'
  const sign = offsetSeconds > 0 ? '+' : ''
  return `${sign}${offsetSeconds.toFixed(1)}s`
}

/**
 * 沉浸播放页右栏 / 全幅歌词舞台：
 * - 顶部呈现当前曲目标题、艺人专辑副标题（流动歌词皮肤下附带居中偏好控件）；
 * - 主体渲染带时间轴高亮、逐字动效、景深模糊、手翻暂停自动跟随与点击定位跳转的歌词滚动列表；
 * - 悬停显现极简歌词工具条（译文开关、±0.5s 偏移微调、换歌词），无歌词时直接引导一键在线刮削。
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
  showTranslation,
  hasTranslations,
  lyricsOffsetSeconds,
  userScrolling,
  onUserScrollActivity,
  onResumeAutoScroll,
  onToggleShowTranslation,
  onAdjustLyricsOffset,
  onResetLyricsOffset,
  onScrapeCurrent,
  onEditCurrentTags,
  onSeekTo,
  theme,
}: ImmersiveLyricsStageProps) {
  const {
    effectiveLyricsAlign,
    lyricsFontStack,
    activeLyricsWeight,
    inactiveLyricsWeight,
    isLightSurface,
    accentColor,
    accentSoftColor,
    fgPrimary,
    fgSecondary,
    fgMuted,
    subtleLineColor,
  } = theme

  const hasTimed = timedLines.length > 0
  const hasAnyLyrics = hasTimed || Boolean(plainLyrics)
  const hasNonZeroOffset = Math.abs(lyricsOffsetSeconds) >= 0.01
  const pillBg = isLightSurface
    ? 'rgba(255, 255, 255, 0.88)'
    : 'rgba(20, 24, 32, 0.82)'

  return (
    <div className="group/lyrics relative flex h-[430px] max-h-[62vh] min-w-0 flex-col">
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
        onWheel={hasTimed ? onUserScrollActivity : undefined}
        onTouchMove={hasTimed ? onUserScrollActivity : undefined}
        className="lyrics-mask flex-1 space-y-4 overflow-x-hidden overflow-y-auto py-3 pr-2"
      >
        {hasTimed ? (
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
                showTranslation={showTranslation}
                lyricsOffsetSeconds={lyricsOffsetSeconds}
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
            className={`flex flex-col gap-3 py-10 text-sm ${
              effectiveLyricsAlign === 'center'
                ? 'items-center text-center'
                : 'items-start text-left'
            }`}
            style={{ color: fgMuted }}
          >
            <span>当前曲目暂无歌词</span>
            {current && (onScrapeCurrent || onEditCurrentTags) && (
              <div className="flex flex-wrap items-center gap-2">
                {onScrapeCurrent && (
                  <button
                    type="button"
                    onClick={onScrapeCurrent}
                    className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-full px-3.5 text-xs font-medium text-white shadow-sm transition hover:brightness-110"
                    style={{ background: accentColor }}
                  >
                    <Sparkles className="h-3.5 w-3.5" />
                    <span>在线匹配歌词与封面</span>
                  </button>
                )}
                {onEditCurrentTags && (
                  <button
                    type="button"
                    onClick={onEditCurrentTags}
                    className="melo-pressable inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                    style={{
                      borderColor: subtleLineColor,
                      color: fgSecondary,
                    }}
                  >
                    <Tag className="h-3.5 w-3.5" />
                    <span>编辑歌曲信息</span>
                  </button>
                )}
              </div>
            )}
          </div>
        )}
      </div>

      {/* 手动翻阅歌词时浮出「回到当前歌词」胶囊，避免强行抢滚 */}
      <AnimatePresence>
        {userScrolling && hasTimed && activeLyricIdx >= 0 && (
          <m.div
            key="resume-lyrics-follow"
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: 6 }}
            transition={{ duration: MOTION_DURATION.fast, ease: MOTION_EASE }}
            className="pointer-events-none absolute right-0 bottom-10 left-0 z-10 flex justify-center"
          >
            <button
              type="button"
              onClick={onResumeAutoScroll}
              className="melo-pressable pointer-events-auto inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-[11px] font-medium shadow-sm transition hover:brightness-105"
              style={{
                background: pillBg,
                borderColor: accentColor,
                color: accentColor,
              }}
            >
              <LocateFixed className="h-3 w-3" />
              <span>回到当前歌词</span>
            </button>
          </m.div>
        )}
      </AnimatePresence>

      {/* 极简歌词微调工具条：悬停歌词区或存在时间偏移时显现，平时隐匿不干扰观感 */}
      {current && hasAnyLyrics && (
        <div
          className={`mt-1 flex shrink-0 flex-wrap items-center gap-1.5 text-[11px] transition-opacity duration-200 ${
            effectiveLyricsAlign === 'center'
              ? 'justify-center'
              : 'justify-start'
          } ${
            hasNonZeroOffset
              ? 'opacity-100'
              : 'opacity-0 focus-within:opacity-100 group-hover/lyrics:opacity-100'
          }`}
        >
          {hasTranslations && (
            <button
              type="button"
              onClick={onToggleShowTranslation}
              aria-pressed={showTranslation}
              title={showTranslation ? '隐藏双语译文' : '显示双语译文'}
              className="melo-pressable inline-flex h-6 items-center gap-1 rounded-full border px-2 font-medium transition"
              style={{
                background: showTranslation ? accentSoftColor : 'transparent',
                borderColor: showTranslation ? accentColor : subtleLineColor,
                color: showTranslation ? accentColor : fgSecondary,
              }}
            >
              <span>译</span>
              <span>{showTranslation ? '开' : '关'}</span>
            </button>
          )}

          {hasTimed && (
            <fieldset
              className="inline-flex h-6 items-center overflow-hidden rounded-full border p-0"
              style={{ borderColor: subtleLineColor }}
              aria-label="歌词时间微调"
            >
              <button
                type="button"
                onClick={() => onAdjustLyricsOffset(-0.5)}
                title="歌词延后 0.5 秒"
                aria-label="歌词延后 0.5 秒"
                className="h-full px-2 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{ color: fgSecondary }}
              >
                -0.5s
              </button>
              <button
                type="button"
                onClick={onResetLyricsOffset}
                disabled={!hasNonZeroOffset}
                title="点击归零歌词时间偏移"
                aria-label="重置歌词时间偏移"
                className="font-mono-num h-full border-x px-2 text-[10.5px] font-medium transition disabled:opacity-70"
                style={{
                  borderColor: subtleLineColor,
                  color: hasNonZeroOffset ? accentColor : fgMuted,
                  background: hasNonZeroOffset
                    ? accentSoftColor
                    : 'transparent',
                }}
              >
                {formatOffsetLabel(lyricsOffsetSeconds)}
              </button>
              <button
                type="button"
                onClick={() => onAdjustLyricsOffset(0.5)}
                title="歌词提前 0.5 秒"
                aria-label="歌词提前 0.5 秒"
                className="h-full px-2 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{ color: fgSecondary }}
              >
                +0.5s
              </button>
            </fieldset>
          )}

          {onScrapeCurrent && (
            <button
              type="button"
              onClick={onScrapeCurrent}
              title="重新在线匹配歌词或封面"
              className="melo-pressable inline-flex h-6 items-center gap-1 rounded-full border px-2 transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
              style={{
                borderColor: subtleLineColor,
                color: fgSecondary,
              }}
            >
              <Sparkles className="h-3 w-3" />
              <span>换歌词</span>
            </button>
          )}
        </div>
      )}
    </div>
  )
})
