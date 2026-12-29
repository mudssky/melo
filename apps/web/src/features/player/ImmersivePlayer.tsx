import { useQuery } from '@tanstack/react-query'
import {
  ChevronDown,
  Disc3,
  ListMusic,
  Palette,
  Pause,
  Play,
  Repeat,
  Repeat1,
  Shuffle,
  SkipBack,
  SkipForward,
  Tag,
  Volume1,
  Volume2,
  VolumeX,
} from 'lucide-react'
import { type CSSProperties, useEffect, useMemo, useRef, useState } from 'react'
import {
  type AudioEngineStatus,
  buildSongArtworkUrl,
  createApiClient,
  detectPreferredStreamFormat,
  formatStreamQualityLabel,
  STREAM_QUALITY_OPTIONS,
  type StreamQuality,
  unwrapApiData,
} from '../../api/client'
import {
  RangeSlider,
  useAnimatedPresence,
} from '../../components/MotionPrimitives'
import { formatDuration } from '../../lib/format'
import { findActiveLyricIndex, parseRawLrc } from '../../lib/lyrics'
import {
  FavoriteButton,
  HalfStarRating,
  useSongPreferenceMutation,
} from '../library/PreferenceControls'
import type { TagEditTarget } from '../library/TagEditorDrawer'
import { SKIN_PRESETS, useSkinStore } from '../theme/skinStore'
import { AudioSpectrumCanvas } from './AudioSpectrumCanvas'
import {
  type CoverPalette,
  extractCoverPalette,
  fallbackCoverPalette,
} from './coverPalette'
import { PlayerSkinDrawer } from './PlayerSkinDrawer'
import { getPlayerSkinPreset, usePlayerSkinStore } from './playerSkinStore'
import { usePlayerStore } from './playerStore'

interface ImmersivePlayerProps {
  audioStatus?: AudioEngineStatus
  onEditTags: (target: TagEditTarget) => void
  onToggleExclusive: () => void
}

/**
 * 沉浸式听音与动态换肤播放页：
 * - 支持封面实时动态取色（默认浅色柔光）与多套播放页皮肤（经典黑胶 + 唱针 / 流光方封 / 流动歌词 / 复古磁带）；
 * - 可定制皮肤开放背景跟随主题色、浅/深背景、歌词居左/居中、轻盈渐变/简约动效、非当前行模糊度滑杆及 5 档实时 Canvas 音频频谱（默认山峦极光波）。
 *
 * # 参数
 * - `audioStatus`：当前纯 Rust 音频引擎状态
 * - `onEditTags`：跳转到内嵌标签编辑器的回调
 * - `onToggleExclusive`：切换独占模式回调
 *
 * # 返回值
 * - `JSX.Element | null`
 */
export function ImmersivePlayer({
  audioStatus,
  onEditTags,
  onToggleExclusive,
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
  const setStreamQuality = usePlayerStore((s) => s.setStreamQuality)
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

  const appSkinId = useSkinStore((s) => s.skinId)
  const skinId = usePlayerSkinStore((s) => s.skinId)
  const followAppTheme = usePlayerSkinStore((s) => s.followAppTheme)
  const bgTone = usePlayerSkinStore((s) => s.bgTone)
  const lyricsAlign = usePlayerSkinStore((s) => s.lyricsAlign)
  const lyricsMotion = usePlayerSkinStore((s) => s.lyricsMotion)
  const lyricsBlur = usePlayerSkinStore((s) => s.lyricsBlur)
  const spectrumStyle = usePlayerSkinStore((s) => s.spectrumStyle)

  const [skinDrawerOpen, setSkinDrawerOpen] = useState(false)
  const [imgFailedId, setImgFailedId] = useState<number | null>(null)
  const [seekPreview, setSeekPreview] = useState<number | null>(null)
  const [palette, setPalette] = useState<CoverPalette>(() =>
    fallbackCoverPalette('Melo'),
  )
  const activeLineRef = useRef<HTMLButtonElement | null>(null)
  const { mounted, visible } = useAnimatedPresence(open, 260)
  const preferenceMutation = useSongPreferenceMutation()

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

  const { data: lyricsData } = useQuery({
    queryKey: ['song-lyrics', current?.id],
    enabled: open && current != null,
    queryFn: async () => {
      if (!current) return null
      const api = createApiClient()
      const resp = await api.GET('/api/library/songs/{id}/lyrics', {
        params: { path: { id: current.id } },
      })
      return unwrapApiData(resp)
    },
  })

  const timedLines = useMemo(() => {
    if (!lyricsData) return []
    if (lyricsData.timed && lyricsData.timed.length > 0) {
      return lyricsData.timed.map((line) => ({
        timestampSeconds: line.timestamp_seconds,
        text: line.text,
      }))
    }
    return parseRawLrc(lyricsData.plain ?? lyricsData.lyrics)
  }, [lyricsData])

  const activeLyricIdx = useMemo(
    () => findActiveLyricIndex(timedLines, positionSeconds),
    [timedLines, positionSeconds],
  )

  useEffect(() => {
    if (!open || activeLyricIdx < 0) return
    activeLineRef.current?.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
    })
  }, [open, activeLyricIdx])

  if (!mounted) return null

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

  const effectiveSpectrumStyle = activeSkinMeta.configurable
    ? spectrumStyle
    : skinId === 'retro-tape'
      ? 'bars'
      : 'hills'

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

  const effectiveLyricsMotion = activeSkinMeta.configurable
    ? lyricsMotion
    : 'glow'

  const effectiveLyricsBlur = activeSkinMeta.configurable
    ? lyricsBlur
    : skinId === 'lyric-cinema'
      ? 1.4
      : 0

  // 浅色柔光 vs 深色沉浸自适应语义色阶
  const fgPrimary = isLightSurface ? '#18202c' : '#f3f6f9'
  const fgSecondary = isLightSurface
    ? 'rgba(24, 32, 44, 0.62)'
    : 'rgba(255, 255, 255, 0.62)'
  const fgMuted = isLightSurface
    ? 'rgba(24, 32, 44, 0.42)'
    : 'rgba(255, 255, 255, 0.42)'
  const glassBtnStyle = {
    background: isLightSurface
      ? 'rgba(255, 255, 255, 0.62)'
      : 'rgba(255, 255, 255, 0.08)',
    borderColor: isLightSurface
      ? 'rgba(24, 32, 44, 0.12)'
      : 'rgba(255, 255, 255, 0.16)',
    color: fgPrimary,
  }
  const activeGlassBtnStyle = {
    background: accentSoftColor,
    borderColor: accentColor,
    color: accentColor,
  }
  const controlTone: 'theme' | 'dark' = isLightSurface ? 'theme' : 'dark'

  const maxDuration = Math.max(
    1,
    durationSeconds || current?.durationSeconds || 0,
  )
  const daemonSpecLabel = audioStatus?.exclusive_mode
    ? 'Pure Rust · Exclusive'
    : 'Pure Rust · Shared'

  const hasCoverImg = current != null && imgFailedId !== current.id
  const fallbackCoverStyle = {
    background: `radial-gradient(circle at 28% 24%, ${palette.spectrumDark[2]}cc, transparent 58%), linear-gradient(135deg, ${palette.spectrumLight[0]} 0%, ${palette.spectrumLight[1]} 100%)`,
  }
  const [pR, pG, pB] = palette.primary
  const [sR, sG, sB] = palette.secondary
  // 浅色柔光下采用封面同色系半透明彩胶 + 斜向拉丝光泽，深色沉浸下保留深邃黑胶质感
  const vinylDiscStyle = isLightSurface
    ? {
        background: [
          'conic-gradient(from 32deg, rgba(255,255,255,0.48) 0deg, rgba(255,255,255,0.04) 55deg, rgba(255,255,255,0.02) 145deg, rgba(255,255,255,0.44) 195deg, rgba(255,255,255,0.05) 265deg, rgba(255,255,255,0.02) 320deg, rgba(255,255,255,0.48) 360deg)',
          'repeating-radial-gradient(circle at center, rgba(255,255,255,0.12) 0px, rgba(255,255,255,0.02) 1.5px, rgba(15,23,42,0.07) 2.5px, transparent 4px)',
          `radial-gradient(circle at center, rgba(${pR}, ${pG}, ${pB}, 0.24) 45%, rgba(${pR}, ${pG}, ${pB}, 0.56) 72%, rgba(${sR}, ${sG}, ${sB}, 0.66) 100%)`,
        ].join(', '),
        boxShadow: `inset 0 0 0 1px rgba(255, 255, 255, 0.55), 0 12px 28px -8px rgba(${pR}, ${pG}, ${pB}, 0.34)`,
      }
    : {
        background: [
          'conic-gradient(from 35deg, rgba(255,255,255,0.14) 0deg, transparent 60deg, transparent 170deg, rgba(255,255,255,0.12) 215deg, transparent 285deg, rgba(255,255,255,0.14) 360deg)',
          'repeating-radial-gradient(circle at center, #1b1e26 0px, #1b1e26 2px, #252a35 3px, #161920 5px)',
        ].join(', '),
        boxShadow:
          'inset 0 0 0 1px rgba(255, 255, 255, 0.1), 0 16px 36px rgba(0, 0, 0, 0.42)',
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
    </div>
  ) : null

  return (
    <section
      data-state={visible ? 'open' : 'closed'}
      className="melo-sheet-up fixed inset-0 z-50 grid grid-rows-[58px_1fr_56px_96px] overflow-hidden transition-[background] duration-700"
      style={
        {
          background: pageBackground,
          color: fgPrimary,
          // 将封面动态主色注入沉浸页局部令牌：抽屉选中项、悬停图标、滑块圆点全部自动同色系联动
          '--accent-primary': accentColor,
          '--accent-soft': accentSoftColor,
        } as CSSProperties
      }
      aria-label="沉浸歌词播放页"
    >
      {/* 流动歌词皮肤专属：双色缓慢呼吸光斑动效层 */}
      {skinId === 'lyric-cinema' && (
        <div className="pointer-events-none absolute inset-0 overflow-hidden">
          <div
            className="absolute -top-24 -left-24 h-[420px] w-[420px] rounded-full opacity-35 blur-3xl transition-colors duration-1000"
            style={{
              background: palette.accentDark,
              animation: isPlaying ? 'pulse 6s ease-in-out infinite' : 'none',
            }}
          />
          <div
            className="absolute -right-24 bottom-12 h-[380px] w-[380px] rounded-full opacity-30 blur-3xl transition-colors duration-1000"
            style={{
              background: palette.spectrumDark[1],
              animation: isPlaying ? 'pulse 8s ease-in-out infinite' : 'none',
            }}
          />
        </div>
      )}

      {/* Top Minimal Header */}
      <div className="relative z-10 flex items-center justify-between px-7">
        <button
          type="button"
          onClick={() => setImmersiveOpen(false)}
          className="melo-pressable inline-flex items-center gap-1 rounded-md border px-3 py-1.5 text-xs backdrop-blur-sm transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
          style={glassBtnStyle}
        >
          <ChevronDown className="h-4 w-4" />
          <span>收起 (Esc)</span>
        </button>

        <button
          type="button"
          onClick={() => setSkinDrawerOpen(true)}
          className="melo-pressable inline-flex items-center gap-1.5 rounded-md border px-3 py-1.5 text-xs backdrop-blur-sm transition hover:border-[var(--accent-primary)]"
          style={skinDrawerOpen ? activeGlassBtnStyle : glassBtnStyle}
        >
          <Palette className="h-3.5 w-3.5" style={{ color: accentColor }} />
          <span>播放页换肤 · {activeSkinMeta.name}</span>
        </button>
      </div>

      {/* Main Stage（随皮肤形态切换双栏/单栏） */}
      <div className="relative z-10 flex min-h-0 items-center justify-center px-8">
        <div
          className={`grid w-full items-center gap-10 ${
            skinId === 'lyric-cinema'
              ? 'max-w-[740px] grid-cols-1'
              : 'max-w-[980px] grid-cols-1 md:grid-cols-[340px_minmax(340px,1fr)] md:gap-16'
          }`}
        >
          {/* Left Visual Stage（流动歌词皮肤隐藏左侧封面，给歌词全幅空间） */}
          {skinId !== 'lyric-cinema' && (
            <div className="flex flex-col items-center">
              {skinId === 'classic-vinyl' ? (
                /* 皮肤 1：经典唱机（极简白/暗圆角机身 + 封面同色半透明无孔彩胶 + 弯折金属唱针） */
                <div
                  className="relative flex h-72 w-72 items-center justify-center rounded-[32px] border md:h-[328px] md:w-[328px]"
                  style={{
                    background: isLightSurface
                      ? 'rgba(255, 255, 255, 0.9)'
                      : 'rgba(24, 28, 36, 0.82)',
                    borderColor: isLightSurface
                      ? 'rgba(255, 255, 255, 0.96)'
                      : 'rgba(255, 255, 255, 0.14)',
                    boxShadow: isLightSurface
                      ? `0 22px 48px -18px rgba(${pR}, ${pG}, ${pB}, 0.3), 0 2px 10px rgba(15, 23, 42, 0.05)`
                      : '0 24px 54px -16px rgba(0, 0, 0, 0.6)',
                    backdropFilter: 'blur(20px)',
                  }}
                >
                  {/* 内凹唱片槽 */}
                  <div
                    className="flex h-[248px] w-[248px] items-center justify-center rounded-full md:h-[276px] md:w-[276px]"
                    style={{
                      background: isLightSurface
                        ? 'rgba(241, 244, 249, 0.85)'
                        : 'rgba(12, 15, 20, 0.68)',
                      boxShadow: isLightSurface
                        ? 'inset 0 2px 6px rgba(15, 23, 42, 0.07)'
                        : 'inset 0 2px 8px rgba(0, 0, 0, 0.48)',
                    }}
                  >
                    {/* 无黑孔旋转彩胶/黑胶圆盘 */}
                    <div
                      className={`relative flex h-[226px] w-[226px] items-center justify-center rounded-full p-8 md:h-[252px] md:w-[252px] vinyl-spin ${
                        isPlaying ? '' : 'vinyl-spin-paused'
                      }`}
                      style={vinylDiscStyle}
                    >
                      <div
                        className="relative flex h-full w-full items-center justify-center overflow-hidden rounded-full"
                        style={{
                          ...fallbackCoverStyle,
                          boxShadow: isLightSurface
                            ? '0 0 0 5px rgba(255, 255, 255, 0.32), 0 4px 14px rgba(15, 23, 42, 0.18)'
                            : '0 0 0 4px rgba(255, 255, 255, 0.1), 0 4px 14px rgba(0, 0, 0, 0.4)',
                        }}
                      >
                        {hasCoverImg ? (
                          <img
                            src={buildSongArtworkUrl(current.id, 'full')}
                            alt={current.title}
                            onError={() => setImgFailedId(current.id)}
                            className="h-full w-full object-cover"
                          />
                        ) : (
                          <div className="flex flex-col items-center justify-center gap-1 text-white/90">
                            <Disc3 className="h-10 w-10 opacity-85" />
                          </div>
                        )}
                      </div>
                    </div>
                  </div>

                  {/* 右上角精致弯折金属唱针（顶部配重 + 转轴座 + 弧形银臂 + 唱头；播放落盘，暂停抬离） */}
                  <svg
                    viewBox="0 0 88 228"
                    aria-hidden="true"
                    className="pointer-events-none absolute -top-2 right-2.5 h-[228px] w-[88px] overflow-visible drop-shadow-[0_6px_10px_rgba(15,23,42,0.18)] transition-transform duration-500 ease-out"
                    style={{
                      transformOrigin: '60px 44px',
                      transform: isPlaying ? 'rotate(11deg)' : 'rotate(-10deg)',
                    }}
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
                    {/* 顶部金属平衡配重块 */}
                    <rect
                      x="58"
                      y="2"
                      width="4"
                      height="32"
                      rx="2"
                      fill="url(#melo-tonearm-metal)"
                    />
                    <rect
                      x="50"
                      y="8"
                      width="20"
                      height="14"
                      rx="2.5"
                      fill="url(#melo-tonearm-metal)"
                    />
                    {/* 弧形金属唱臂 */}
                    <path
                      d="M60 46 L60 156 Q60 176 44 190"
                      fill="none"
                      stroke="url(#melo-tonearm-metal)"
                      strokeWidth="4.2"
                      strokeLinecap="round"
                    />
                    {/* 唱头与细短唱针 */}
                    <g transform="translate(41 193) rotate(42)">
                      <rect
                        x="-8"
                        y="-12"
                        width="16"
                        height="26"
                        rx="8"
                        fill={isLightSurface ? '#ffffff' : '#e2e8f0'}
                        stroke="#cbd5e1"
                        strokeWidth="1"
                      />
                      <circle
                        cx="0"
                        cy="2"
                        r="3.2"
                        fill="none"
                        stroke="#cbd5e1"
                        strokeWidth="1"
                      />
                      <line
                        x1="7"
                        y1="10"
                        x2="14"
                        y2="20"
                        stroke="#94a3b8"
                        strokeWidth="1.6"
                        strokeLinecap="round"
                      />
                    </g>
                    {/* 圆形转轴座 */}
                    <circle
                      cx="60"
                      cy="44"
                      r="13.5"
                      fill={isLightSurface ? '#ffffff' : '#cbd5e1'}
                      stroke="#cbd5e1"
                      strokeWidth="1.2"
                    />
                    <circle
                      cx="60"
                      cy="44"
                      r="7.5"
                      fill={isLightSurface ? '#f1f5f9' : '#94a3b8'}
                      stroke="#e2e8f0"
                      strokeWidth="1"
                    />
                  </svg>
                </div>
              ) : skinId === 'retro-tape' ? (
                /* 皮肤 4：复古双卷轴磁带机（自带旋转齿轮动效） */
                <div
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
                </div>
              ) : (
                /* 皮肤 2：流光方封（大圆角封面 + 主色柔光底影） */
                <div
                  className="relative flex h-64 w-64 items-center justify-center overflow-hidden rounded-2xl border shadow-2xl transition-shadow duration-700 md:h-[320px] md:w-[320px]"
                  style={{
                    ...fallbackCoverStyle,
                    borderColor: isLightSurface
                      ? 'rgba(255, 255, 255, 0.7)'
                      : 'rgba(255, 255, 255, 0.14)',
                    boxShadow: `0 24px 60px -12px ${accentColor}55`,
                  }}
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
                </div>
              )}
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
                effectiveLyricsAlign === 'center' ? 'text-center' : 'text-left'
              }`}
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
              {/* 流动歌词皮肤无左侧封面，轻量居中置于艺人副标题下方 */}
              {skinId === 'lyric-cinema' && preferenceControlsNode && (
                <div className="mt-2.5 flex justify-center">
                  {preferenceControlsNode}
                </div>
              )}
            </div>

            <div className="lyrics-mask flex-1 space-y-4 overflow-x-hidden overflow-y-auto py-3 pr-2">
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

                  return (
                    <button
                      key={`${line.timestampSeconds}-${line.text}`}
                      ref={active ? activeLineRef : null}
                      type="button"
                      onClick={() => seekTo(line.timestampSeconds)}
                      className={`group flex w-full min-w-0 items-center gap-3 pr-1 transition-all duration-300 ${
                        effectiveLyricsAlign === 'center'
                          ? 'justify-center text-center'
                          : 'justify-between text-left'
                      }`}
                      style={{
                        fontSize: active
                          ? effectiveLyricsMotion === 'glow'
                            ? '22px'
                            : '20px'
                          : '16px',
                        fontWeight: active ? 600 : 400,
                        color: active ? accentColor : fgMuted,
                        filter:
                          blurPx > 0
                            ? `blur(${blurPx.toFixed(1)}px)`
                            : undefined,
                        textShadow:
                          active && effectiveLyricsMotion === 'glow'
                            ? `0 0 18px ${accentColor}44`
                            : undefined,
                      }}
                    >
                      <span className="min-w-0 break-words leading-snug">
                        {line.text}
                      </span>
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
                  className={`space-y-2.5 text-[15px] leading-relaxed whitespace-pre-wrap ${
                    effectiveLyricsAlign === 'center'
                      ? 'text-center'
                      : 'text-left'
                  }`}
                  style={{ color: fgSecondary }}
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
                  当前曲目暂无内嵌歌词，可点击下方「编辑内嵌标签」或前往插件中心搜歌词写回音频本体。
                </div>
              )}
            </div>
          </div>
        </div>
      </div>

      {/* 控制区正上方的居中聚焦 60fps 声波天际线（收拢在视觉中心、两端自然渐隐） */}
      <div className="pointer-events-none relative z-10 mx-auto flex h-full w-full max-w-[740px] items-end px-6">
        <AudioSpectrumCanvas
          styleType={effectiveSpectrumStyle}
          isPlaying={isPlaying}
          active={open}
          colors={spectrumColors}
          className="h-[46px]"
        />
      </div>

      {/* Bottom Full Immersive Transport Bar */}
      <div className="relative z-10 grid grid-cols-1 items-center gap-4 px-8 pb-4 md:grid-cols-[1fr_1.6fr_1fr]">
        <div className="hidden min-w-0 flex-col gap-1.5 md:flex">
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
                className="melo-pressable inline-flex items-center gap-1 rounded border px-2 py-0.5 text-[11px] backdrop-blur-sm transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
                style={glassBtnStyle}
              >
                <Tag className="h-3 w-3" />
                编辑内嵌标签
              </button>
            )}
            <span className="truncate text-[11px]" style={{ color: fgMuted }}>
              来自「{playlistLabel}」
            </span>
          </div>
        </div>

        <div className="flex flex-col items-center gap-2">
          <div className="flex items-center gap-4">
            <button
              type="button"
              onClick={cycleRepeatMode}
              className="rounded-full p-2 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{
                color: repeatMode === 'list' ? fgSecondary : accentColor,
                background: repeatMode === 'list' ? undefined : accentSoftColor,
              }}
              aria-label="切换循环模式"
            >
              {repeatMode === 'one' ? (
                <Repeat1 className="h-4 w-4" />
              ) : repeatMode === 'shuffle' ? (
                <Shuffle className="h-4 w-4" />
              ) : (
                <Repeat className="h-4 w-4" />
              )}
            </button>
            <button
              type="button"
              onClick={stepPrev}
              className="rounded-full p-2 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: fgPrimary }}
              aria-label="上一首"
            >
              <SkipBack className="h-5 w-5" />
            </button>
            <button
              type="button"
              onClick={togglePlay}
              className="melo-pressable flex h-11 w-14 items-center justify-center rounded-full text-white transition hover:brightness-110"
              style={{
                background: accentColor,
                boxShadow: `0 8px 22px -6px ${accentColor}`,
              }}
              aria-label={isPlaying ? '暂停' : '播放'}
            >
              {isPlaying ? (
                <Pause className="h-5 w-5" />
              ) : (
                <Play className="h-5 w-5 translate-x-0.5" />
              )}
            </button>
            <button
              type="button"
              onClick={() => stepNext(false)}
              className="rounded-full p-2 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: fgPrimary }}
              aria-label="下一首"
            >
              <SkipForward className="h-5 w-5" />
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

        <div className="hidden items-center justify-end gap-2.5 md:flex">
          {outputTarget === 'browser' ? (
            <select
              value={streamQuality}
              onChange={(e) =>
                setStreamQuality(e.target.value as StreamQuality)
              }
              aria-label="沉浸页流媒体音质"
              title="切换远程流媒体音质档位"
              className="font-mono-num h-7 cursor-pointer rounded border px-2 text-[11px] outline-none backdrop-blur-sm transition hover:border-[var(--accent-primary)]"
              style={glassBtnStyle}
            >
              {STREAM_QUALITY_OPTIONS.map((opt) => (
                <option
                  key={opt.value}
                  value={opt.value}
                  style={{
                    background: isLightSurface ? '#ffffff' : '#161c22',
                    color: isLightSurface ? '#18202c' : '#ffffff',
                  }}
                >
                  {
                    formatStreamQualityLabel(
                      opt.value,
                      detectPreferredStreamFormat(),
                    ).compact
                  }
                </option>
              ))}
            </select>
          ) : (
            <button
              type="button"
              onClick={onToggleExclusive}
              className="melo-pressable font-mono-num rounded border px-2.5 py-1 text-[11px] backdrop-blur-sm transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
              style={glassBtnStyle}
            >
              {daemonSpecLabel}
            </button>
          )}

          <div className="hidden items-center gap-1.5 lg:flex">
            <button
              type="button"
              onClick={toggleMute}
              className="melo-pressable rounded-full p-1.5 transition hover:bg-[var(--accent-soft)] hover:text-[var(--accent-primary)]"
              style={{ color: muted ? accentColor : fgSecondary }}
              aria-label={muted ? '取消静音' : '静音'}
              title={`音量 ${muted ? 0 : volume}%`}
            >
              {muted || volume === 0 ? (
                <VolumeX className="h-4 w-4" />
              ) : volume < 50 ? (
                <Volume1 className="h-4 w-4" />
              ) : (
                <Volume2 className="h-4 w-4" />
              )}
            </button>
            <RangeSlider
              value={muted ? 0 : volume}
              max={100}
              onChange={setVolume}
              wheelStep={5}
              formatTooltip={(v) => `${Math.round(v)}%`}
              tone={controlTone}
              accentColor={accentColor}
              ariaLabel="沉浸页音量"
              className="w-20"
            />
          </div>

          <button
            type="button"
            onClick={() => setPlaylistDrawerOpen(!playlistDrawerOpen)}
            className="melo-pressable inline-flex items-center gap-1.5 rounded-md border px-2.5 py-1.5 text-xs backdrop-blur-sm transition hover:border-[var(--accent-primary)] hover:text-[var(--accent-primary)]"
            style={playlistDrawerOpen ? activeGlassBtnStyle : glassBtnStyle}
          >
            <ListMusic className="h-3.5 w-3.5" />
            <span>播放列表 ({tracks.length})</span>
          </button>
        </div>
      </div>

      {/* 播放页专属换肤与频谱设置抽屉 */}
      <PlayerSkinDrawer
        open={skinDrawerOpen}
        onClose={() => setSkinDrawerOpen(false)}
      />
    </section>
  )
}
