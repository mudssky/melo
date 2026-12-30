import {
  BarChart3,
  ChevronDown,
  Disc3,
  Gauge,
  ListMusic,
  Palette,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Speaker,
  Tag,
} from 'lucide-react'
import { AnimatePresence, m } from 'motion/react'
import { type CSSProperties, useEffect, useMemo, useRef, useState } from 'react'
import {
  type AudioEngineStatus,
  buildSongArtworkUrl,
  detectPreferredStreamFormat,
  formatStreamQualityLabel,
} from '../../api/client'
import {
  MOTION_DURATION,
  MOTION_EASE,
  MOTION_SPRING_GENTLE,
  RangeSlider,
} from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { findActiveLyricIndex, parseRichLyrics } from '../../lib/lyrics'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from '../library/PreferenceControls'
import type { TagEditTarget } from '../library/TagEditorDrawer'
import type { SongFootprintTarget } from '../stats/SongFootprintDrawer'
import { SKIN_PRESETS, useSkinStore } from '../theme/skinStore'
import { AnimatedLyricLine, useLivePlaybackTime } from './AnimatedLyricLine'
import { AudioSpectrumCanvas } from './AudioSpectrumCanvas'
import type { AudioPopoverAnchor } from './AudioStatusPopover'
import {
  type CoverPalette,
  extractCoverPalette,
  fallbackCoverPalette,
} from './coverPalette'
import {
  buildLyricsFontStack,
  ensureCustomLyricsFontLoaded,
} from './lyricsFontLoader'
import { PlayerSkinDrawer } from './PlayerSkinDrawer'
import { getPlayerSkinPreset, usePlayerSkinStore } from './playerSkinStore'
import { usePlayerStore } from './playerStore'
import { useSongLyrics } from './useSongLyrics'
import { VolumePopoverButton } from './VolumePopoverButton'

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
  const positionSeconds = usePlayerStore((s) => s.positionSeconds)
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
  const [seekPreview, setSeekPreview] = useState<number | null>(null)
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

  const { data: lyricsData } = useSongLyrics(current?.id, open)

  const timedLines = useMemo(() => {
    if (!lyricsData) return []
    const fallbackTimed =
      lyricsData.timed && lyricsData.timed.length > 0
        ? lyricsData.timed.map((line) => ({
            timestampSeconds: line.timestamp_seconds,
            text: line.text,
          }))
        : null
    return parseRichLyrics(
      lyricsData.raw ?? lyricsData.lyrics ?? lyricsData.plain,
      fallbackTimed,
      durationSeconds || current?.durationSeconds,
    )
  }, [lyricsData, durationSeconds, current?.durationSeconds])

  const liveTimeSeconds = useLivePlaybackTime(
    open && timedLines.length > 0,
    isPlaying,
    positionSeconds,
  )

  const activeLyricIdx = useMemo(
    () => findActiveLyricIndex(timedLines, liveTimeSeconds),
    [timedLines, liveTimeSeconds],
  )

  useEffect(() => {
    if (!open || activeLyricIdx < 0) return
    activeLineRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
    })
  }, [open, activeLyricIdx])

  const activeSkinMeta = getPlayerSkinPreset(skinId)
  const appSkinMode =
    SKIN_PRESETS.find((item) => item.id === appSkinId)?.mode ?? 'light'

  // 计算当前生效的表面明暗与背景
  const isLightSurface =
    activeSkinMeta.configurable &&
    (followAppTheme ? appSkinMode === 'light' : bgTone === 'light')

  const pageBackground = (() => {
    if (skinId === 'retro-tape') {
      return 'radial-gradient(circle at 26% 32%, rgba(214, 146, 74, 0.24), transparent 52%), linear-gradient(165deg, #211a16 0%, #171310 58%, #100d0b 100%)'
    }
    if (skinId === 'lyric-cinema') {
      return palette.darkBackground
    }
    if (followAppTheme) {
      return 'var(--bg-canvas)'
    }
    return isLightSurface ? palette.lightBackground : palette.darkBackground
  })()

  const accentColor =
    skinId === 'retro-tape'
      ? '#f0a858'
      : followAppTheme
        ? 'var(--accent-primary)'
        : isLightSurface
          ? palette.accentLight
          : palette.accentDark

  const accentSoftColor =
    skinId === 'retro-tape'
      ? 'rgba(240, 168, 88, 0.2)'
      : followAppTheme
        ? 'var(--accent-soft)'
        : isLightSurface
          ? palette.accentSoftLight
          : palette.accentSoftDark

  // 音频频谱、歌词动效与模糊度为跨皮肤全局通用偏好，全部 4 套皮肤一致生效
  const effectiveSpectrumStyle = spectrumStyle

  const spectrumColors: [string, string, string] =
    skinId === 'retro-tape'
      ? ['#f0a858', '#d97a41', '#f6cf8a']
      : isLightSurface
        ? palette.spectrumLight
        : palette.spectrumDark

  const effectiveLyricsAlign =
    skinId === 'lyric-cinema'
      ? 'center'
      : activeSkinMeta.configurable
        ? lyricsAlign
        : 'left'

  const effectiveLyricsMotion = lyricsMotion

  const effectiveLyricsBlur = lyricsBlur
  const lyricsFontStack = buildLyricsFontStack(lyricsFontFamily)
  // 激活行较非激活行保持高一档字重以稳住视觉聚焦（常规 500 对应 600/400，与历史默认一致）
  const activeLyricsWeight = Math.min(700, lyricsFontWeight + 100)
  const inactiveLyricsWeight = lyricsFontWeight === 600 ? 500 : 400

  // 浅色柔光 vs 深色沉浸自适应语义色阶（所有底栏与顶栏控件统一透明融底，按需叠加封面主色）
  const fgPrimary = isLightSurface ? '#18202c' : '#f3f6f9'
  const fgSecondary = isLightSurface
    ? 'rgba(24, 32, 44, 0.66)'
    : 'rgba(255, 255, 255, 0.68)'
  const fgMuted = isLightSurface
    ? 'rgba(24, 32, 44, 0.44)'
    : 'rgba(255, 255, 255, 0.44)'
  const subtleLineColor = isLightSurface
    ? 'rgba(24, 32, 44, 0.24)'
    : 'rgba(255, 255, 255, 0.28)'
  const controlTone: 'theme' | 'dark' = isLightSurface ? 'theme' : 'dark'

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
  // 精准落于彩胶纹路外环→内环（8.2°~13.8°），随播放进度自然推进且全程绝不遮挡中央封面
  const tonearmAngle = tonearmEngaged ? 8.2 + playbackProgress * 5.6 : -6.5
  const daemonSpecShort = audioStatus?.exclusive_mode ? '独占' : '引擎'
  const activeQualityMeta = formatStreamQualityLabel(
    streamQuality,
    detectPreferredStreamFormat(),
  )

  const hasCoverImg = current != null && imgFailedId !== current.id
  const fallbackCoverStyle = {
    background: `radial-gradient(circle at 28% 24%, ${palette.spectrumDark[2]}cc, transparent 58%), linear-gradient(135deg, ${palette.spectrumLight[0]} 0%, ${palette.spectrumLight[1]} 100%)`,
  }
  const [pR, pG, pB] = palette.primary
  const [vinylDeep, vinylMid, vinylRim] = palette.vinylDisc
  // 圆盘固定采用封面色相压暗后的深宝石色阶 + 细腻同心音轨纹路（绝不因浅色封面发白）
  const vinylDiscStyle = isLightSurface
    ? {
        background: [
          'repeating-radial-gradient(circle at center, rgba(255,255,255,0.08) 0px, rgba(255,255,255,0.015) 1px, rgba(0,0,0,0.16) 2px, transparent 3.4px)',
          `radial-gradient(circle at center, ${vinylDeep} 0%, ${vinylDeep} 46%, ${vinylMid} 74%, ${vinylRim} 96%, ${vinylDeep} 100%)`,
        ].join(', '),
        boxShadow: `inset 0 0 0 1.5px rgba(255, 255, 255, 0.22), inset 0 0 18px rgba(0, 0, 0, 0.34), 0 14px 30px -10px rgba(${pR}, ${pG}, ${pB}, 0.42)`,
      }
    : {
        background: [
          'repeating-radial-gradient(circle at center, rgba(255,255,255,0.06) 0px, transparent 1.2px, rgba(0,0,0,0.34) 2.2px, transparent 3.8px)',
          `radial-gradient(circle at center, #14171f 0%, #171b24 52%, ${vinylDeep} 86%, #11141a 100%)`,
        ].join(', '),
        boxShadow:
          'inset 0 0 0 1px rgba(255, 255, 255, 0.12), inset 0 0 22px rgba(0, 0, 0, 0.55), 0 16px 36px rgba(0, 0, 0, 0.5)',
      }

  // 物理固定光源各向异性拉丝高光（不随唱片旋转，模拟金属/彩胶音轨在顶光下的斜向蝴蝶光泽与高光折射点）
  const vinylStaticSheenStyle: CSSProperties = {
    background: [
      // 主对角宽幅拉丝光泽扇面（左上 ↔ 右下）
      'conic-gradient(from -38deg, rgba(255,255,255,0.42) 0deg, rgba(255,255,255,0.12) 18deg, transparent 48deg, transparent 132deg, rgba(255,255,255,0.08) 160deg, rgba(255,255,255,0.38) 182deg, rgba(255,255,255,0.12) 202deg, transparent 234deg, transparent 318deg, rgba(255,255,255,0.14) 342deg, rgba(255,255,255,0.42) 360deg)',
      // 次对角细锐星芒反光带（形成多个细腻光泽反光点）
      'conic-gradient(from 48deg, transparent 0deg, rgba(255,255,255,0.22) 8deg, transparent 18deg, transparent 172deg, rgba(255,255,255,0.18) 184deg, transparent 196deg, transparent 360deg)',
      // 外缘柔光倒角高光环
      'radial-gradient(circle at 30% 24%, rgba(255,255,255,0.26) 0%, transparent 46%)',
    ].join(', '),
    mixBlendMode: 'screen',
  }

  const preferenceControlsNode = current ? (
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
  ) : null

  const fallbackBaseBg = isLightSurface ? '#f4f5f8' : '#0f1218'
  const trackAnimKey = current?.id != null ? String(current.id) : 'empty'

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
          className="fixed inset-0 z-[49] bg-black/38 backdrop-blur-[2px]"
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
          className="fixed inset-0 z-50 grid grid-rows-[58px_1fr_44px_96px] overflow-hidden shadow-2xl"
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
                  className={`absolute -top-24 -left-24 h-[420px] w-[420px] rounded-full opacity-35 blur-3xl transition-colors duration-1000 ${
                    isPlaying ? 'melo-aurora-breathe' : ''
                  }`}
                  style={{
                    background: palette.accentDark,
                  }}
                />
                <div
                  className={`absolute -right-24 bottom-12 h-[380px] w-[380px] rounded-full opacity-30 blur-3xl transition-colors duration-1000 ${
                    isPlaying ? 'melo-aurora-breathe' : ''
                  }`}
                  style={{
                    background: palette.spectrumDark[1],
                    animationDelay: isPlaying ? '-3.2s' : undefined,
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
                                <AnimatePresence
                                  mode="popLayout"
                                  initial={false}
                                >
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
                                    {hasCoverImg ? (
                                      <img
                                        src={buildSongArtworkUrl(
                                          current.id,
                                          'full',
                                        )}
                                        alt={current.title}
                                        onError={() =>
                                          setImgFailedId(current.id)
                                        }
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
                              transition:
                                'transform 900ms cubic-bezier(0.22, 1, 0.36, 1)',
                              filter:
                                'drop-shadow(0 6px 10px rgba(15, 23, 42, 0.16))',
                            }}
                          >
                            {/* 内层：播放时模拟黑胶偏心的轻柔自然微晃 */}
                            <g
                              className={
                                tonearmEngaged ? 'melo-tonearm-sway' : undefined
                              }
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
                            {hasCoverImg ? (
                              <img
                                src={buildSongArtworkUrl(current.id, 'full')}
                                alt={current.title}
                                onError={() => setImgFailedId(current.id)}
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
              )}

              {/* Right / Full-width Lyrics Column */}
              <div className="flex h-[430px] max-h-[62vh] min-w-0 flex-col">
                <div
                  className={`shrink-0 pb-4 ${
                    effectiveLyricsAlign === 'center'
                      ? 'text-center'
                      : 'text-left'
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
                      <p
                        className="mt-1 truncate text-sm"
                        style={{ color: fgSecondary }}
                      >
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
                      const distance = Math.abs(idx - activeLyricIdx)
                      const blurPx =
                        active || effectiveLyricsBlur <= 0
                          ? 0
                          : Math.min(
                              effectiveLyricsBlur,
                              effectiveLyricsBlur *
                                (0.55 + Math.min(distance, 3) * 0.15),
                            )
                      const activeScale = active
                        ? effectiveLyricsMotion === 'simple'
                          ? 1.12
                          : 1.2
                        : 1

                      return (
                        <button
                          key={`${line.timestampSeconds}-${line.text}`}
                          ref={active ? activeLineRef : null}
                          type="button"
                          onClick={() => seekTo(line.timestampSeconds)}
                          className={`group flex w-full min-w-0 items-center gap-3 pr-1 transition-[transform,filter,opacity] duration-300 ease-[cubic-bezier(0.22,1,0.36,1)] ${
                            effectiveLyricsAlign === 'center'
                              ? 'justify-center text-center'
                              : 'justify-between text-left'
                          }`}
                          style={{
                            fontFamily: lyricsFontStack,
                            fontSize: `${lyricsFontSize}px`,
                            fontWeight: active
                              ? activeLyricsWeight
                              : inactiveLyricsWeight,
                            transformOrigin:
                              effectiveLyricsAlign === 'center'
                                ? 'center center'
                                : 'left center',
                            transform: `scale(${activeScale})`,
                            opacity: active
                              ? 1
                              : Math.max(
                                  0.5,
                                  0.86 - Math.min(distance, 4) * 0.08,
                                ),
                            filter:
                              blurPx > 0
                                ? `blur(${blurPx.toFixed(1)}px)`
                                : undefined,
                          }}
                        >
                          <div
                            className={`min-w-0 ${
                              effectiveLyricsAlign === 'center'
                                ? 'max-w-[84%]'
                                : 'max-w-[82%]'
                            }`}
                          >
                            <AnimatedLyricLine
                              line={line}
                              active={active}
                              liveTimeSeconds={liveTimeSeconds}
                              motion={effectiveLyricsMotion}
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
                  ) : lyricsData?.plain ? (
                    <div
                      className={`space-y-2.5 leading-relaxed whitespace-pre-wrap ${
                        effectiveLyricsAlign === 'center'
                          ? 'text-center'
                          : 'text-left'
                      }`}
                      style={{
                        color: fgSecondary,
                        fontFamily: lyricsFontStack,
                        fontSize: `${Math.max(13, lyricsFontSize - 2)}px`,
                        fontWeight: inactiveLyricsWeight,
                      }}
                    >
                      {lyricsData.plain}
                    </div>
                  ) : (
                    <div
                      className={`py-12 text-sm ${
                        effectiveLyricsAlign === 'center'
                          ? 'text-center'
                          : 'text-left'
                      }`}
                      style={{ color: fgMuted }}
                    >
                      当前曲目暂无歌词，可点击下方「编辑歌曲信息」或前往插件中心搜索补全。
                    </div>
                  )}
                </div>
              </div>
            </div>
          </m.div>

          {/* 44px 默认安全留白占位，使默认频谱与主舞台视觉分离；实际频谱独立渲染于 z-[5] 底层氛围槽，拉高时永不遮挡主舞台歌词与控件 */}
          <div aria-hidden="true" className="pointer-events-none" />

          {/* 控制区正上方的宽幅多峰 60fps 声波天际线（z-[5] 位于主舞台 z-10 之下，定高裁剪杜绝遮挡与溢出） */}
          <div className="pointer-events-none absolute inset-x-0 bottom-[96px] z-[5] mx-auto flex w-full max-w-[920px] items-end overflow-hidden px-6">
            <AnimatePresence mode="wait">
              {effectiveSpectrumStyle !== 'none' && (
                <m.div
                  key={effectiveSpectrumStyle}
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
                    styleType={effectiveSpectrumStyle}
                    isPlaying={isPlaying}
                    active={open}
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
          <m.div
            initial={{ opacity: 0, y: 14 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.26, delay: 0.06, ease: MOTION_EASE }}
            className="relative z-10 grid grid-cols-1 items-center gap-4 px-8 pb-4 md:grid-cols-[1fr_1.6fr_1fr]"
          >
            <div className="hidden min-w-0 flex-col gap-1 md:flex">
              <div
                className="truncate text-[13px] font-medium"
                style={{ color: fgPrimary }}
              >
                {current
                  ? `${current.title} - ${current.artist || '未知艺人'}`
                  : 'Melo v2'}
              </div>
              <div className="flex items-center gap-2">
                {current && (
                  <button
                    type="button"
                    onClick={() => {
                      setPlaylistDrawerOpen(false)
                      onEditTags({
                        id: current.id,
                        title: current.title,
                        artist: current.artist,
                        album: current.album,
                      })
                    }}
                    title="编辑歌曲信息、封面与歌词"
                    className="melo-pressable -ml-1.5 inline-flex shrink-0 items-center gap-1 whitespace-nowrap rounded-full px-1.5 py-0.5 text-[11px] transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                    style={{ color: fgSecondary }}
                  >
                    <Tag className="h-3 w-3 shrink-0" />
                    <span>编辑歌曲信息</span>
                  </button>
                )}
                <span
                  className="truncate text-[11px]"
                  style={{ color: fgMuted }}
                >
                  来自「{playlistLabel}」
                </span>
              </div>
            </div>

            <div className="flex flex-col items-center gap-2">
              <div className="flex items-center gap-2.5 sm:gap-3">
                <button
                  type="button"
                  onClick={cycleRepeatMode}
                  title={
                    repeatMode === 'list'
                      ? '列表循环'
                      : repeatMode === 'one'
                        ? '单曲循环'
                        : '随机播放'
                  }
                  className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                  style={{
                    color: repeatMode === 'list' ? fgSecondary : accentColor,
                    background:
                      repeatMode === 'list' ? undefined : accentSoftColor,
                  }}
                  aria-label="切换循环模式"
                >
                  <AnimatePresence mode="wait" initial={false}>
                    <m.span
                      key={repeatMode}
                      initial={{ opacity: 0, scale: 0.72, rotate: -20 }}
                      animate={{ opacity: 1, scale: 1, rotate: 0 }}
                      exit={{ opacity: 0, scale: 0.72, rotate: 20 }}
                      transition={{
                        duration: MOTION_DURATION.instant,
                        ease: MOTION_EASE,
                      }}
                      className="inline-flex items-center justify-center"
                    >
                      {repeatMode === 'one' ? (
                        <Repeat1 className="h-[18px] w-[18px]" />
                      ) : repeatMode === 'shuffle' ? (
                        <Shuffle className="h-[18px] w-[18px]" />
                      ) : (
                        <Repeat className="h-[18px] w-[18px]" />
                      )}
                    </m.span>
                  </AnimatePresence>
                </button>
                <button
                  type="button"
                  onClick={stepPrev}
                  className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                  style={{ color: fgPrimary }}
                  aria-label="上一首"
                >
                  <SkipBack className="h-[19px] w-[19px]" />
                </button>
                <button
                  type="button"
                  onClick={togglePlay}
                  className="melo-pressable flex h-10 w-10 items-center justify-center rounded-full text-white transition hover:brightness-110"
                  style={{
                    background: accentColor,
                    boxShadow: isPlaying
                      ? `0 8px 22px -4px ${accentColor}`
                      : `0 4px 12px -4px ${accentColor}99`,
                  }}
                  aria-label={isPlaying ? '暂停' : '播放'}
                >
                  <AnimatePresence mode="wait" initial={false}>
                    <m.span
                      key={isPlaying ? 'pause' : 'play'}
                      initial={{ opacity: 0, scale: 0.7 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.7 }}
                      transition={{
                        duration: MOTION_DURATION.instant,
                        ease: MOTION_EASE,
                      }}
                      className="inline-flex items-center justify-center"
                    >
                      {isPlaying ? (
                        <Pause className="h-[18px] w-[18px]" />
                      ) : (
                        <Play className="h-[18px] w-[18px] translate-x-0.5" />
                      )}
                    </m.span>
                  </AnimatePresence>
                </button>
                <button
                  type="button"
                  onClick={() => stepNext(false)}
                  className="melo-pressable inline-flex h-9 w-9 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                  style={{ color: fgPrimary }}
                  aria-label="下一首"
                >
                  <SkipForward className="h-[19px] w-[19px]" />
                </button>
                <VolumePopoverButton
                  volume={volume}
                  muted={muted}
                  onChangeVolume={setVolume}
                  onToggleMute={toggleMute}
                  size="md"
                  surface={isLightSurface ? 'light' : 'dark'}
                  accentColor={accentColor}
                  accentSoftColor={accentSoftColor}
                  iconColor={fgSecondary}
                  tintRgb={palette.primary}
                />
                {/* 窄屏沉浸页内联换肤、音质与播放列表入口 */}
                <button
                  type="button"
                  onClick={() => setSkinDrawerOpen(true)}
                  aria-label="切换播放页皮肤"
                  title={`当前皮肤：${activeSkinMeta.name}`}
                  className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
                  style={{
                    color: skinDrawerOpen ? accentColor : fgSecondary,
                    background: skinDrawerOpen ? accentSoftColor : undefined,
                  }}
                >
                  <Palette className="h-4 w-4" />
                </button>
                <button
                  type="button"
                  onClick={(e) => {
                    const rect = e.currentTarget.getBoundingClientRect()
                    onToggleAudioPopover?.({
                      centerX: rect.left + rect.width / 2,
                      top: rect.top,
                    })
                  }}
                  aria-label="打开音质与出声通道设置"
                  title="音质与出声通道"
                  className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
                  style={{
                    color: audioPopoverOpen ? accentColor : fgSecondary,
                    background: audioPopoverOpen ? accentSoftColor : undefined,
                  }}
                >
                  {outputTarget === 'browser' ? (
                    <Gauge className="h-4 w-4" />
                  ) : (
                    <Speaker className="h-4 w-4" />
                  )}
                </button>
                <button
                  type="button"
                  onClick={() => setPlaylistDrawerOpen(!playlistDrawerOpen)}
                  aria-label="打开当前播放列表"
                  title={`播放列表（当前 ${tracks.length} 首）`}
                  className="melo-pressable inline-flex h-8 w-8 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)] md:hidden"
                  style={{
                    color: playlistDrawerOpen ? accentColor : fgSecondary,
                    background: playlistDrawerOpen
                      ? accentSoftColor
                      : undefined,
                  }}
                >
                  <ListMusic className="h-4 w-4" />
                </button>
              </div>

              <div className="flex w-full max-w-[480px] items-center gap-2">
                <span
                  className="font-mono-num w-9 text-right text-[11px]"
                  style={{ color: fgSecondary }}
                >
                  {formatDuration(seekPreview ?? positionSeconds)}
                </span>
                <RangeSlider
                  value={Math.min(positionSeconds, maxDuration)}
                  max={maxDuration}
                  commitOnRelease
                  onCommit={seekTo}
                  onDragChange={(dragging, preview) =>
                    setSeekPreview(dragging ? preview : null)
                  }
                  formatTooltip={(v) => formatDuration(v)}
                  tone={controlTone}
                  accentColor={accentColor}
                  ariaLabel="沉浸页进度"
                  className="flex-1"
                />
                <span
                  className="font-mono-num w-9 text-[11px]"
                  style={{ color: fgMuted }}
                >
                  {formatDuration(durationSeconds || current?.durationSeconds)}
                </span>
              </div>
            </div>

            <div className="hidden shrink-0 items-center justify-end gap-1.5 md:flex">
              <button
                type="button"
                onClick={() => setSkinDrawerOpen(true)}
                title={`换肤与频谱（当前：${activeSkinMeta.name}）`}
                aria-label="切换播放页皮肤与频谱"
                aria-pressed={skinDrawerOpen}
                className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{
                  color: skinDrawerOpen ? accentColor : fgSecondary,
                  background: skinDrawerOpen ? accentSoftColor : undefined,
                }}
              >
                <Palette className="h-[18px] w-[18px]" />
              </button>

              <button
                type="button"
                onClick={(e) => {
                  const rect = e.currentTarget.getBoundingClientRect()
                  onToggleAudioPopover?.({
                    centerX: rect.left + rect.width / 2,
                    top: rect.top,
                  })
                }}
                aria-label="打开音质与出声通道设置"
                aria-expanded={audioPopoverOpen}
                title={
                  outputTarget === 'browser'
                    ? `音质与通道：${activeQualityMeta.compact}（点击弹出选择）`
                    : `当前出声：Daemon ${audioStatus?.exclusive_mode ? '独占直出' : '共享重采样'}（点击切换）`
                }
                className="melo-pressable mx-0.5 inline-flex h-6 shrink-0 items-center gap-1 whitespace-nowrap rounded border px-1.5 text-[10.5px] font-medium transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                style={{
                  background: audioPopoverOpen
                    ? accentSoftColor
                    : 'transparent',
                  borderColor: audioPopoverOpen ? accentColor : subtleLineColor,
                  color: audioPopoverOpen ? accentColor : fgSecondary,
                }}
              >
                {outputTarget === 'browser' ? (
                  <span>{activeQualityMeta.short}</span>
                ) : (
                  <span>{daemonSpecShort}</span>
                )}
              </button>

              <button
                type="button"
                onClick={() => setFloatingLyricsOpen(!floatingLyricsOpen)}
                title={
                  floatingLyricsOpen
                    ? '关闭独立悬浮歌词'
                    : '开启独立悬浮歌词（支持拖拽与画中画小窗）'
                }
                aria-label={
                  floatingLyricsOpen ? '关闭悬浮歌词' : '开启悬浮歌词'
                }
                aria-pressed={floatingLyricsOpen}
                className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{
                  color: floatingLyricsOpen ? accentColor : fgSecondary,
                  background: floatingLyricsOpen ? accentSoftColor : undefined,
                }}
              >
                <span className="inline-flex h-[18px] w-[18px] items-center justify-center rounded-[4px] border-[1.35px] border-current text-[11px] font-medium leading-none">
                  词
                </span>
              </button>

              <button
                type="button"
                onClick={() => setPlaylistDrawerOpen(!playlistDrawerOpen)}
                title={`播放列表（当前 ${tracks.length} 首）`}
                aria-label="打开当前播放列表"
                aria-pressed={playlistDrawerOpen}
                className="melo-pressable inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-full transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
                style={{
                  color: playlistDrawerOpen ? accentColor : fgSecondary,
                  background: playlistDrawerOpen ? accentSoftColor : undefined,
                }}
              >
                <ListMusic className="h-[18px] w-[18px]" />
              </button>
            </div>
          </m.div>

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
