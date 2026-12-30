import { BarChart3, ChevronDown } from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import { type CSSProperties, useEffect, useMemo, useRef, useState } from 'react'
import { type AudioEngineStatus, buildSongArtworkUrl } from '../../api/client'
import { MOTION_DURATION, MOTION_EASE } from '../../components/MotionPrimitives'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from '../library/PreferenceControls'
import type { TagEditTarget } from '../library/TagEditorDrawer'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { useSkinStore } from '../theme/skinStore'
import { useActiveLyricIndex } from './AnimatedLyricLine'
import { AudioSpectrumCanvas } from './AudioSpectrumCanvas'
import type { AudioPopoverAnchor } from './AudioStatusPopover'
import {
  type CoverPalette,
  extractCoverPalette,
  fallbackCoverPalette,
} from './coverPalette'
import { ImmersiveArtworkStage } from './ImmersiveArtworkStage'
import { ImmersiveLyricsStage } from './ImmersiveLyricsStage'
import { ImmersiveTransportBar } from './ImmersiveTransportBar'
import { ensureCustomLyricsFontLoaded } from './lyricsFontLoader'
import { PlayerSkinDrawer } from './PlayerSkinDrawer'
import { usePlayerSkinStore } from './playerSkinStore'
import { usePlayerStore } from './playerStore'
import { resolveImmersiveTheme } from './resolveImmersiveTheme'
import { useRichSongLyrics } from './useSongLyrics'

interface ImmersivePlayerProps {
  audioStatus?: AudioEngineStatus
  audioPopoverOpen?: boolean
  onToggleAudioPopover?: (anchor?: AudioPopoverAnchor) => void
  onEditTags: (target: TagEditTarget) => void
  onInspectSong: (target: SongFootprintTarget) => void
}

/**
 * 沉浸式听音与动态换肤播放页：
 * - 支持封面实时动态取色（默认浅色柔光）与多套播放页皮肤（经典黑胶 + 唱针 / 流光方封 / 流动歌词 / 复古磁带）；
 * - 可定制皮肤开放背景跟随主题色、浅/深背景、歌词居左/居中、轻盈渐变/简约动效、非当前行模糊度滑杆及 5 档实时 Canvas 音频频谱（默认山峦极光波）。
 *
 * # 参数
 * - `audioStatus`：当前纯 Rust 音频引擎状态
 * - `audioPopoverOpen`：音质与出声通道浮窗是否展开
 * - `onToggleAudioPopover`：切换音质与出声通道浮窗回调
 * - `onEditTags`：打开「编辑歌曲信息」抽屉的回调
 * - `onInspectSong`：查看单曲听歌足迹抽屉的回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function ImmersivePlayer({
  audioStatus,
  audioPopoverOpen = false,
  onToggleAudioPopover,
  onEditTags,
  onInspectSong,
}: ImmersivePlayerProps) {
  const open = usePlayerStore((s) => s.immersiveOpen)
  const tracks = usePlayerStore((s) => s.tracks)
  const currentIndex = usePlayerStore((s) => s.currentIndex)
  const playlistLabel = usePlayerStore((s) => s.playlistLabel)
  const isPlaying = usePlayerStore((s) => s.isPlaying)
  // 沉浸页收起时停止订阅 4Hz 播放进度，避免隐藏状态下每 250ms 空转重渲染
  const positionSeconds = usePlayerStore((s) =>
    s.immersiveOpen ? s.positionSeconds : 0,
  )
  const durationSeconds = usePlayerStore((s) => s.durationSeconds)
  const repeatMode = usePlayerStore((s) => s.repeatMode)
  const outputTarget = usePlayerStore((s) => s.outputTarget)
  const streamQuality = usePlayerStore((s) => s.streamQuality)
  const volume = usePlayerStore((s) => s.volume)
  const muted = usePlayerStore((s) => s.muted)
  const setVolume = usePlayerStore((s) => s.setVolume)
  const toggleMute = usePlayerStore((s) => s.toggleMute)
  const playlistDrawerOpen = usePlayerStore((s) => s.playlistDrawerOpen)
  const togglePlay = usePlayerStore((s) => s.togglePlay)
  const stepNext = usePlayerStore((s) => s.stepNext)
  const stepPrev = usePlayerStore((s) => s.stepPrev)
  const seekTo = usePlayerStore((s) => s.seekTo)
  const cycleRepeatMode = usePlayerStore((s) => s.cycleRepeatMode)
  const setImmersiveOpen = usePlayerStore((s) => s.setImmersiveOpen)
  const setPlaylistDrawerOpen = usePlayerStore((s) => s.setPlaylistDrawerOpen)
  const floatingLyricsOpen = usePlayerStore((s) => s.floatingLyricsOpen)
  const setFloatingLyricsOpen = usePlayerStore((s) => s.setFloatingLyricsOpen)

  const appSkinId = useSkinStore((s) => s.skinId)
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const followAppTheme = usePlayerSkinStore((s) => s.followAppTheme)
  const bgTone = usePlayerSkinStore((s) => s.bgTone)
  const lyricsAlign = usePlayerSkinStore((s) => s.lyricsAlign)
  const lyricsMotion = usePlayerSkinStore((s) => s.lyricsMotion)
  const lyricsBlur = usePlayerSkinStore((s) => s.lyricsBlur)
  const lyricsFontFamily = usePlayerSkinStore((s) => s.lyricsFontFamily)
  const lyricsFontId = usePlayerSkinStore((s) => s.lyricsFontId)
  const lyricsFontWeight = usePlayerSkinStore((s) => s.lyricsFontWeight)
  const lyricsFontSize = usePlayerSkinStore((s) => s.lyricsFontSize)
  const spectrumStyle = usePlayerSkinStore((s) => s.spectrumStyle)
  const spectrumHeight = usePlayerSkinStore((s) => s.spectrumHeight)
  const spectrumIntensity = usePlayerSkinStore((s) => s.spectrumIntensity)
  const spectrumOpacity = usePlayerSkinStore((s) => s.spectrumOpacity)

  const [skinDrawerOpen, setSkinDrawerOpen] = useState(false)
  const [imgFailedId, setImgFailedId] = useState<number | null>(null)
  const [palette, setPalette] = useState<CoverPalette>(() =>
    fallbackCoverPalette('Melo'),
  )
  const activeLineRef = useRef<HTMLButtonElement | null>(null)
  const [stageReady, setStageReady] = useState(false)
  const preferenceMutation = useSongPreferenceMutation()

  // 打开沉浸页后在页面滑升接近落位时标记舞台就绪，让经典唱机金属唱针在入场后优雅落盘
  useEffect(() => {
    if (!open) {
      setStageReady(false)
      return
    }
    const timer = window.setTimeout(() => {
      setStageReady(true)
    }, 240)
    return () => {
      window.clearTimeout(timer)
    }
  }, [open])

  const current =
    currentIndex >= 0 && currentIndex < tracks.length
      ? tracks[currentIndex]
      : null
  const currentId = current?.id ?? null
  const fallbackPaletteSeed =
    current?.album?.trim() ||
    current?.artist?.trim() ||
    current?.title ||
    'Melo'

  // 切歌时从封面毫秒级提取动态配色（带缓存，无图时稳定映射到 6 组精选柔和默认色板）
  useEffect(() => {
    if (!open) return
    if (currentId == null) {
      setPalette(fallbackCoverPalette('Melo'))
      return
    }
    let cancelled = false
    const url = buildSongArtworkUrl(currentId, 'thumb')
    void extractCoverPalette(url, fallbackPaletteSeed).then((next) => {
      if (!cancelled) setPalette(next)
    })
    return () => {
      cancelled = true
    }
  }, [open, currentId, fallbackPaletteSeed])

  // 收起沉浸页时一并关闭播放页换肤抽屉
  useEffect(() => {
    if (!open && skinDrawerOpen) {
      setSkinDrawerOpen(false)
    }
  }, [open, skinDrawerOpen])

  // 打开沉浸页或切换自定义字体时，幂等预热注册自定义 FontFace
  useEffect(() => {
    if (!open || lyricsFontId == null || !lyricsFontFamily) return
    void ensureCustomLyricsFontLoaded(lyricsFontId, lyricsFontFamily, document)
  }, [open, lyricsFontId, lyricsFontFamily])

  const { data: lyricsData, timedLines } = useRichSongLyrics(
    current?.id,
    open,
    durationSeconds || current?.durationSeconds,
  )

  // 主渲染瓶颈消除后，打开播放列表与换肤抽屉时继续保持频谱与逐字歌词自然律动（兼顾换肤页实时调节预览）
  const stageVisualsActive = open

  const activeLyricIdx = useActiveLyricIndex(
    open && timedLines.length > 0,
    isPlaying,
    timedLines,
    positionSeconds,
  )

  useEffect(() => {
    if (!open || activeLyricIdx < 0) return
    activeLineRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
    })
  }, [open, activeLyricIdx])

  const theme = useMemo(
    () =>
      resolveImmersiveTheme({
        skinId,
        appSkinId,
        followAppTheme,
        bgTone,
        lyricsAlign,
        lyricsFontFamily,
        lyricsFontWeight,
        palette,
      }),
    [
      skinId,
      appSkinId,
      followAppTheme,
      bgTone,
      lyricsAlign,
      lyricsFontFamily,
      lyricsFontWeight,
      palette,
    ],
  )

  const {
    isLightSurface,
    pageBackground,
    fallbackBaseBg,
    accentColor,
    accentSoftColor,
    spectrumColors,
    fgPrimary,
    fgSecondary,
    controlTone,
  } = theme

  const maxDuration = Math.max(
    1,
    durationSeconds || current?.durationSeconds || 0,
  )
  const playbackProgress = Math.max(
    0,
    Math.min(1, positionSeconds / maxDuration),
  )
  // 打开沉浸页首帧先位于外侧休息位，就绪后顺滑落针；暂停或收起时优雅抬回外侧
  const tonearmEngaged = open && stageReady && isPlaying
  // 精准落于彩胶纹路外环→内环（8.2°~13.8°），按 0.1° 量化避免 4Hz 微小浮点抖动穿透 React.memo
  const tonearmAngle = tonearmEngaged
    ? Math.round((8.2 + playbackProgress * 5.6) * 10) / 10
    : -6.5

  const hasCoverImg = current != null && imgFailedId !== current.id
  const trackAnimKey = current?.id != null ? String(current.id) : 'empty'

  const preferenceControlsNode = useMemo(
    () =>
      current ? (
        <div className="flex items-center justify-center gap-3 rounded-full px-3 py-1 transition-colors hover:bg-black/[0.03] dark:hover:bg-white/[0.05]">
          <FavoriteButton
            isFavorite={Boolean(current.isFavorite)}
            tone={controlTone}
            size="md"
            label={current.title}
            onToggle={() =>
              preferenceMutation.mutate({
                songId: current.id,
                isFavorite: !current.isFavorite,
              })
            }
          />
          <span
            aria-hidden="true"
            className="h-3.5 w-px"
            style={{
              background: isLightSurface
                ? 'rgba(24, 32, 44, 0.14)'
                : 'rgba(255, 255, 255, 0.16)',
            }}
          />
          <HalfStarRating
            value={current.rating ?? 0}
            tone={controlTone}
            size="md"
            showValue
            ariaLabel={`${current.title} 半星评分`}
            onChange={(nextRating) =>
              preferenceMutation.mutate({
                songId: current.id,
                rating: nextRating,
              })
            }
          />
          <span
            aria-hidden="true"
            className="h-3.5 w-px"
            style={{
              background: isLightSurface
                ? 'rgba(24, 32, 44, 0.14)'
                : 'rgba(255, 255, 255, 0.16)',
            }}
          />
          <button
            type="button"
            onClick={() =>
              onInspectSong({
                id: current.id,
                title: current.title,
                artist: current.artist,
                album: current.album,
              })
            }
            title="查看这首歌的听歌足迹与播放记录"
            aria-label="查看单曲听歌足迹"
            className="melo-pressable inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] font-medium transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
            style={{ color: fgSecondary }}
          >
            <BarChart3 className="h-3.5 w-3.5" />
            <span>足迹</span>
          </button>
        </div>
      ) : null,
    [
      current,
      controlTone,
      isLightSurface,
      fgSecondary,
      onInspectSong,
      preferenceMutation,
    ],
  )

  return (
    <AnimatePresence>
      {open && (
        <m.div
          key="immersive-backdrop"
          aria-hidden="true"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.28, ease: MOTION_EASE }}
          className="fixed inset-0 z-[49] bg-black/38"
        />
      )}
      {open && (
        <m.section
          key="immersive-player"
          initial={{ y: '100%', borderRadius: 24 }}
          animate={{
            y: '0%',
            borderRadius: 0,
            transition: {
              y: { duration: 0.4, ease: MOTION_EASE },
              borderRadius: { duration: 0.36, ease: MOTION_EASE },
            },
          }}
          exit={{
            y: '100%',
            borderRadius: 24,
            transition: {
              y: { duration: 0.32, ease: [0.32, 0.72, 0, 1] },
              borderRadius: { duration: 0.24, ease: [0.32, 0.72, 0, 1] },
            },
          }}
          className="fixed inset-0 z-50 grid grid-rows-[58px_1fr_44px_6.5rem] overflow-hidden shadow-2xl"
          style={
            {
              background: fallbackBaseBg,
              color: fgPrimary,
              // 将封面动态主色注入沉浸页局部令牌：抽屉选中项、悬停图标、滑块圆点全部自动同色系联动
              '--accent-primary': accentColor,
              '--accent-soft': accentSoftColor,
            } as CSSProperties
          }
          aria-label="沉浸歌词播放页"
        >
          {/* 双层氛围背景渐变 Crossfade：解决 CSS 原生无法插值 radial/linear-gradient 导致的切歌背景硬跳 */}
          <div
            aria-hidden="true"
            className="pointer-events-none absolute inset-0 z-0 overflow-hidden"
          >
            <AnimatePresence initial={false}>
              <m.div
                key={pageBackground}
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.65, ease: 'easeInOut' }}
                className="absolute inset-0"
                style={{ background: pageBackground }}
              />
            </AnimatePresence>
          </div>

          {/* 流动歌词皮肤专属：双色缓慢呼吸光斑动效层（接入 AnimatePresence 与双轨减弱动效控制） */}
          <AnimatePresence>
            {skinId === 'lyric-cinema' && (
              <m.div
                key="lyric-cinema-aurora"
                initial={{ opacity: 0 }}
                animate={{ opacity: 1 }}
                exit={{ opacity: 0 }}
                transition={{ duration: 0.45, ease: MOTION_EASE }}
                className="pointer-events-none absolute inset-0 z-[1] overflow-hidden"
              >
                <div
                  className={`absolute -top-36 -left-36 h-[560px] w-[560px] rounded-full opacity-35 ${
                    isPlaying && !playlistDrawerOpen && !skinDrawerOpen
                      ? 'melo-aurora-breathe'
                      : ''
                  }`}
                  style={{
                    background: `radial-gradient(circle, ${palette.accentDark} 0%, transparent 70%)`,
                  }}
                />
                <div
                  className={`absolute -right-36 -bottom-4 h-[520px] w-[520px] rounded-full opacity-30 ${
                    isPlaying && !playlistDrawerOpen && !skinDrawerOpen
                      ? 'melo-aurora-breathe'
                      : ''
                  }`}
                  style={{
                    background: `radial-gradient(circle, ${palette.spectrumDark[1]} 0%, transparent 70%)`,
                    animationDelay:
                      isPlaying && !playlistDrawerOpen && !skinDrawerOpen
                        ? '-3.2s'
                        : undefined,
                  }}
                />
              </m.div>
            )}
          </AnimatePresence>

          {/* Top Minimal Header：仅保留极简透明向下收起箭头，其余交互统一归口底部控制区 */}
          <m.div
            initial={{ opacity: 0, y: -6 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.22, delay: 0.04, ease: MOTION_EASE }}
            className="relative z-10 flex items-center justify-between px-7"
          >
            <button
              type="button"
              onClick={() => setImmersiveOpen(false)}
              title="收起播放页 (Esc)"
              aria-label="收起播放页"
              className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: fgSecondary }}
            >
              <ChevronDown className="h-5 w-5" />
            </button>
          </m.div>

          {/* Main Stage（随皮肤形态切换双栏/单栏） */}
          <m.div
            initial={{ opacity: 0, y: 22 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.34, delay: 0.1, ease: MOTION_EASE }}
            className="relative z-10 flex min-h-0 items-center justify-center px-8"
          >
            <div
              className={`grid w-full items-center gap-10 ${
                skinId === 'lyric-cinema'
                  ? 'max-w-[740px] grid-cols-1'
                  : 'max-w-[1040px] grid-cols-1 md:grid-cols-[392px_minmax(340px,1fr)] md:gap-16'
              }`}
            >
              {/* Left Visual Stage（流动歌词皮肤隐藏左侧封面，给歌词全幅空间；切皮肤平滑交叉缩放） */}
              {skinId !== 'lyric-cinema' && (
                <ImmersiveArtworkStage
                  skinId={skinId}
                  current={current}
                  trackAnimKey={trackAnimKey}
                  hasCoverImg={hasCoverImg}
                  onCoverImgError={setImgFailedId}
                  isPlaying={isPlaying}
                  animationsPaused={playlistDrawerOpen || skinDrawerOpen}
                  tonearmEngaged={tonearmEngaged}
                  tonearmAngle={tonearmAngle}
                  palette={palette}
                  theme={theme}
                  preferenceControlsNode={preferenceControlsNode}
                />
              )}

              {/* Right / Full-width Lyrics Column */}
              <ImmersiveLyricsStage
                skinId={skinId}
                current={current}
                trackAnimKey={trackAnimKey}
                preferenceControlsNode={preferenceControlsNode}
                lyricsFontFamily={lyricsFontFamily}
                lyricsFontSize={lyricsFontSize}
                lyricsMotion={lyricsMotion}
                lyricsBlur={lyricsBlur}
                timedLines={timedLines}
                plainLyrics={lyricsData?.plain}
                activeLyricIdx={activeLyricIdx}
                activeLineRef={activeLineRef}
                isPlaying={isPlaying}
                liveRafActive={stageVisualsActive}
                onSeekTo={seekTo}
                theme={theme}
              />
            </div>
          </m.div>

          {/* 44px 默认安全留白占位，使默认频谱与主舞台视觉分离；实际频谱独立渲染于 z-[5] 底层氛围槽，拉高时永不遮挡主舞台歌词与控件 */}
          <div aria-hidden="true" className="pointer-events-none" />

          {/* 控制区正上方的宽幅多峰 60fps 声波天际线（z-[5] 位于主舞台 z-10 之下，bottom-[6.5rem] 与底栏等比对齐杜绝大字号顶撞） */}
          <div className="pointer-events-none absolute inset-x-0 bottom-[6.5rem] z-[5] mx-auto flex w-full max-w-[920px] items-end overflow-hidden px-6">
            <AnimatePresence mode="wait">
              {spectrumStyle !== 'none' && (
                <m.div
                  key={spectrumStyle}
                  initial={{ opacity: 0, y: 6 }}
                  animate={{ opacity: 1, y: 0 }}
                  exit={{ opacity: 0, y: 4 }}
                  transition={{
                    duration: MOTION_DURATION.base,
                    ease: MOTION_EASE,
                  }}
                  className="w-full"
                >
                  <AudioSpectrumCanvas
                    styleType={spectrumStyle}
                    isPlaying={isPlaying}
                    active={stageVisualsActive}
                    colors={spectrumColors}
                    height={spectrumHeight}
                    intensity={spectrumIntensity}
                    opacity={spectrumOpacity}
                  />
                </m.div>
              )}
            </AnimatePresence>
          </div>

          {/* Bottom Full Immersive Transport Bar */}
          <ImmersiveTransportBar
            current={current}
            playlistLabel={playlistLabel}
            tracksCount={tracks.length}
            isPlaying={isPlaying}
            positionSeconds={positionSeconds}
            durationSeconds={durationSeconds}
            maxDuration={maxDuration}
            repeatMode={repeatMode}
            outputTarget={outputTarget}
            streamQuality={streamQuality}
            volume={volume}
            muted={muted}
            audioStatus={audioStatus}
            audioPopoverOpen={audioPopoverOpen}
            skinDrawerOpen={skinDrawerOpen}
            floatingLyricsOpen={floatingLyricsOpen}
            playlistDrawerOpen={playlistDrawerOpen}
            palette={palette}
            theme={theme}
            onEditCurrentTags={() => {
              if (!current) return
              setPlaylistDrawerOpen(false)
              onEditTags({
                id: current.id,
                title: current.title,
                artist: current.artist,
                album: current.album,
              })
            }}
            onCycleRepeatMode={cycleRepeatMode}
            onStepPrev={stepPrev}
            onTogglePlay={togglePlay}
            onStepNext={() => stepNext(false)}
            onSeekTo={seekTo}
            onChangeVolume={setVolume}
            onToggleMute={toggleMute}
            onOpenSkinDrawer={() => setSkinDrawerOpen(true)}
            onToggleAudioPopover={onToggleAudioPopover}
            onToggleFloatingLyrics={() =>
              setFloatingLyricsOpen(!floatingLyricsOpen)
            }
            onTogglePlaylistDrawer={() =>
              setPlaylistDrawerOpen(!playlistDrawerOpen)
            }
          />

          {/* 播放页专属换肤与频谱设置抽屉 */}
          <PlayerSkinDrawer
            open={skinDrawerOpen}
            onClose={() => setSkinDrawerOpen(false)}
          />
        </m.section>
      )}
    </AnimatePresence>
  )
}
