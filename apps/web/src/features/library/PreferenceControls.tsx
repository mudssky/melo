import {
  type InfiniteData,
  useMutation,
  useQueryClient,
} from '@tanstack/react-query'
import { Heart, Star } from 'lucide-react'
import { m } from 'motion/react'
import { useState } from 'react'
import {
  createApiClient,
  type LibraryStats,
  type SongDetail,
  unwrapApiData,
} from '../../api/client'
import type { components } from '../../api/schema.d.ts'
import { MOTION_EASE } from '../../components/MotionPrimitives'
import { usePlayerStore } from '../player/playerStore'

type SongPage = components['schemas']['LibrarySongPage']

/**
 * 将半星整数评分（`0..=10`）格式化为人类可读的星级文案（如 `4.5`、`5.0` 或 `未评分`）。
 *
 * # 参数
 * - `rating`：半星评分整数（`0..=10`）
 *
 * # 返回值
 * - `string`：格式化后的星级文本
 */
export function formatHalfStarRating(
  rating: number | null | undefined,
): string {
  const clamped = Math.max(0, Math.min(10, Math.round(rating ?? 0)))
  if (clamped === 0) return '未评分'
  return (clamped / 2).toFixed(1)
}

export interface UpdatePreferenceInput {
  songId: number
  isFavorite?: boolean
  rating?: number
}

/**
 * 更新单首歌曲红心喜欢与半星评分的统一 Mutation Hook（纯 SQLite 持久化、支持乐观更新与跨视图联动）。
 *
 * # 参数
 * - `onNotify`：可选轻量提示回调
 *
 * # 返回值
 * - React Query mutation 对象
 */
export function useSongPreferenceMutation(onNotify?: (msg: string) => void) {
  const queryClient = useQueryClient()

  return useMutation({
    mutationFn: async ({
      songId,
      isFavorite,
      rating,
    }: UpdatePreferenceInput) => {
      const api = createApiClient()
      const resp = await api.PATCH('/api/library/songs/{id}/preference', {
        params: { path: { id: songId } },
        body: {
          ...(isFavorite !== undefined ? { is_favorite: isFavorite } : {}),
          ...(rating !== undefined ? { rating } : {}),
        },
      })
      return unwrapApiData(resp)
    },
    onMutate: async (vars) => {
      // 1. 立即同步当前播放列表（底栏 + 沉浸播放页瞬间响应）
      usePlayerStore.getState().patchTrackPreference(vars.songId, {
        isFavorite: vars.isFavorite,
        rating: vars.rating,
      })

      // 2. 乐观更新所有已缓存的曲库分页列表
      let previousFavorite: boolean | undefined
      queryClient.setQueriesData<InfiniteData<SongPage>>(
        { queryKey: ['library-songs'] },
        (old) => {
          if (!old) return old
          return {
            ...old,
            pages: old.pages.map((page) => ({
              ...page,
              items: page.items.map((item) => {
                if (item.id !== vars.songId) return item
                if (previousFavorite === undefined) {
                  previousFavorite = Boolean(item.is_favorite)
                }
                return {
                  ...item,
                  ...(vars.isFavorite !== undefined
                    ? { is_favorite: vars.isFavorite }
                    : {}),
                  ...(vars.rating !== undefined ? { rating: vars.rating } : {}),
                }
              }),
            })),
          }
        },
      )

      // 3. 乐观更新单曲详情与曲库红心统计数
      queryClient.setQueryData<SongDetail | null>(
        ['song-detail', vars.songId],
        (old) =>
          old
            ? {
                ...old,
                ...(vars.isFavorite !== undefined
                  ? { is_favorite: vars.isFavorite }
                  : {}),
                ...(vars.rating !== undefined ? { rating: vars.rating } : {}),
              }
            : old,
      )

      if (
        vars.isFavorite !== undefined &&
        previousFavorite !== undefined &&
        previousFavorite !== vars.isFavorite
      ) {
        queryClient.setQueryData<LibraryStats>(['library-stats'], (old) => {
          if (!old) return old
          const delta = vars.isFavorite ? 1 : -1
          return {
            ...old,
            favorites: Math.max(0, (old.favorites ?? 0) + delta),
          }
        })
      }
    },
    onSuccess: (updated) => {
      usePlayerStore.getState().patchTrackPreference(updated.song_id, {
        isFavorite: updated.is_favorite,
        rating: updated.rating,
      })
    },
    onError: (err) => {
      onNotify?.(
        `保存偏好失败：${err instanceof Error ? err.message : String(err)}`,
      )
    },
    onSettled: (_data, _err, vars) => {
      void queryClient.invalidateQueries({ queryKey: ['library-songs'] })
      void queryClient.invalidateQueries({ queryKey: ['library-folders'] })
      void queryClient.invalidateQueries({ queryKey: ['playlist-detail'] })
      void queryClient.invalidateQueries({ queryKey: ['library-stats'] })
      void queryClient.invalidateQueries({
        queryKey: ['song-detail', vars.songId],
      })
    },
  })
}

interface FavoriteButtonProps {
  isFavorite: boolean
  onToggle: () => void
  disabled?: boolean
  tone?: 'theme' | 'dark'
  size?: 'sm' | 'md'
  label?: string
}

/**
 * 一键红心收藏按钮（与半星评分完全独立）。
 *
 * # 参数
 * - `isFavorite`：当前是否已喜欢
 * - `onToggle`：点击切换回调
 * - `disabled`：是否禁用
 * - `tone`：色彩风格（`theme` 跟随主题，`dark` 适配沉浸歌词页）
 * - `size`：图标尺寸（`sm` / `md`）
 * - `label`：可选无障碍名称后缀
 *
 * # 返回值
 * - `JSX.Element`
 */
export function FavoriteButton({
  isFavorite,
  onToggle,
  disabled = false,
  tone = 'theme',
  size = 'sm',
  label,
}: FavoriteButtonProps) {
  const iconClass = size === 'md' ? 'h-4 w-4' : 'h-3.5 w-3.5'
  const inactiveColor =
    tone === 'dark' ? 'rgba(255, 255, 255, 0.55)' : 'var(--text-muted)'
  const activeColor = '#e5486d'

  return (
    <button
      type="button"
      disabled={disabled}
      onClick={(e) => {
        e.stopPropagation()
        onToggle()
      }}
      title={isFavorite ? '取消喜欢' : '加入「我喜欢的音乐」'}
      aria-label={
        label
          ? `${isFavorite ? '取消喜欢' : '喜欢'} ${label}`
          : isFavorite
            ? '取消喜欢'
            : '喜欢'
      }
      aria-pressed={isFavorite}
      className={`melo-pressable inline-flex items-center justify-center rounded-md p-1 transition ${
        tone === 'dark' ? 'hover:bg-white/10' : 'hover:bg-[var(--bg-hover)]'
      }`}
      style={{ color: isFavorite ? activeColor : inactiveColor }}
    >
      <m.span
        key={isFavorite ? 'fav-on' : 'fav-off'}
        initial={isFavorite ? { scale: 0.78 } : false}
        animate={isFavorite ? { scale: [0.78, 1.24, 0.96, 1] } : { scale: 1 }}
        transition={{ duration: 0.28, ease: MOTION_EASE }}
        className="inline-flex items-center justify-center"
      >
        <Heart
          className={iconClass}
          fill={isFavorite ? 'currentColor' : 'none'}
        />
      </m.span>
    </button>
  )
}

interface HalfStarRatingProps {
  /** 半星评分值（`0..=10`，`0` 表示未评分，`1..=10` 对应 `0.5..=5.0` 星）。 */
  value: number
  /** 提交新半星值回调（点击当前相同分值自动归零清空）。 */
  onChange: (nextRating: number) => void
  disabled?: boolean
  tone?: 'theme' | 'dark'
  size?: 'sm' | 'md'
  showValue?: boolean
  ariaLabel?: string
}

/**
 * 5 颗星半星评分控件（`0.5–5.0` 星，底层存 `0..=10` 整数）：
 * - 每颗星左半区对应 `.5`、右半区对应整星；
 * - 再次点击当前已选分值即归零清除评分；
 * - 支持键盘左右方向键 ±0.5 星与 `0`/`Backspace` 清除。
 *
 * # 参数
 * - `value`：当前半星评分（`0..=10`）
 * - `onChange`：评分变更回调
 * - `disabled`：是否禁用
 * - `tone`：色彩风格（`theme` / `dark`）
 * - `size`：星星尺寸（`sm` / `md`）
 * - `showValue`：是否在右侧展示分值文本
 * - `ariaLabel`：无障碍分组名称
 *
 * # 返回值
 * - `JSX.Element`
 */
export function HalfStarRating({
  value,
  onChange,
  disabled = false,
  tone = 'theme',
  size = 'sm',
  showValue = false,
  ariaLabel = '曲目半星评分',
}: HalfStarRatingProps) {
  const [hoverRating, setHoverRating] = useState<number | null>(null)
  const clamped = Math.max(0, Math.min(10, Math.round(value)))
  const display = hoverRating ?? clamped

  const iconClass = size === 'md' ? 'h-4 w-4' : 'h-3.5 w-3.5'
  const starBoxClass = size === 'md' ? 'h-5 w-4' : 'h-4 w-3.5'
  const activeColor = tone === 'dark' ? '#f5b942' : '#d99116'
  const emptyColor =
    tone === 'dark' ? 'rgba(255, 255, 255, 0.28)' : 'var(--border-strong)'

  const handleSelect = (candidate: number) => {
    if (disabled) return
    // 再次点击同一分值即清除评分（回到 0）
    const next = candidate === clamped ? 0 : candidate
    onChange(next)
  }

  return (
    <div
      role="slider"
      tabIndex={disabled ? -1 : 0}
      aria-label={ariaLabel}
      aria-valuemin={0}
      aria-valuemax={5}
      aria-valuenow={clamped / 2}
      aria-valuetext={
        clamped === 0 ? '未评分' : `${formatHalfStarRating(clamped)} 星`
      }
      onMouseLeave={() => setHoverRating(null)}
      onKeyDown={(e) => {
        if (disabled) return
        if (e.key === 'ArrowRight' || e.key === 'ArrowUp') {
          e.preventDefault()
          onChange(Math.min(10, clamped + 1))
        } else if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') {
          e.preventDefault()
          onChange(Math.max(0, clamped - 1))
        } else if (
          e.key === '0' ||
          e.key === 'Backspace' ||
          e.key === 'Delete'
        ) {
          e.preventDefault()
          onChange(0)
        }
      }}
      className="inline-flex items-center gap-0.5 rounded outline-none focus-visible:ring-1 focus-visible:ring-[var(--accent-primary)]"
      title={
        hoverRating != null
          ? hoverRating === clamped
            ? `点击清除评分（当前 ${formatHalfStarRating(clamped)}★）`
            : `设为 ${formatHalfStarRating(hoverRating)}★`
          : clamped > 0
            ? `${formatHalfStarRating(clamped)}★（支持半星，再点当前星清除）`
            : '点击打分（支持 0.5–5.0 半星）'
      }
    >
      {[1, 2, 3, 4, 5].map((starIndex) => {
        const halfValue = starIndex * 2 - 1
        const fullValue = starIndex * 2
        const fillState =
          display >= fullValue
            ? 'full'
            : display >= halfValue
              ? 'half'
              : 'empty'

        const hoveredHere =
          hoverRating != null &&
          hoverRating >= halfValue &&
          hoverRating <= fullValue

        return (
          <span
            key={starIndex}
            className={`relative inline-flex ${starBoxClass} items-center justify-center transition-transform duration-150 ${
              hoveredHere ? 'scale-115' : ''
            }`}
          >
            {/* 底层空星轮廓 */}
            <Star
              className={`${iconClass} pointer-events-none transition-colors`}
              style={{ color: emptyColor }}
            />
            {/* 满星或半星高亮覆盖层 */}
            {fillState !== 'empty' && (
              <span
                className={`pointer-events-none absolute inset-y-0 left-0 flex items-center overflow-hidden ${
                  fillState === 'half' ? 'w-1/2' : 'w-full'
                }`}
              >
                <Star
                  className={`${iconClass} shrink-0`}
                  style={{ color: activeColor }}
                  fill="currentColor"
                />
              </span>
            )}
            {/* 左半星与右整星点击热区 */}
            <button
              type="button"
              tabIndex={-1}
              disabled={disabled}
              aria-label={`评分为 ${formatHalfStarRating(halfValue)} 星`}
              onMouseEnter={() => setHoverRating(halfValue)}
              onClick={(e) => {
                e.stopPropagation()
                handleSelect(halfValue)
              }}
              className="absolute inset-y-0 left-0 w-1/2 cursor-pointer bg-transparent"
            />
            <button
              type="button"
              tabIndex={-1}
              disabled={disabled}
              aria-label={`评分为 ${formatHalfStarRating(fullValue)} 星`}
              onMouseEnter={() => setHoverRating(fullValue)}
              onClick={(e) => {
                e.stopPropagation()
                handleSelect(fullValue)
              }}
              className="absolute inset-y-0 right-0 w-1/2 cursor-pointer bg-transparent"
            />
          </span>
        )
      })}
      {showValue && (
        <span
          className="font-mono-num ml-1 min-w-[2.1em] text-[11px]"
          style={{
            color:
              display > 0
                ? activeColor
                : tone === 'dark'
                  ? 'rgba(255, 255, 255, 0.45)'
                  : 'var(--text-muted)',
          }}
        >
          {display > 0 ? formatHalfStarRating(display) : '—'}
        </span>
      )}
    </div>
  )
}
