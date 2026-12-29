import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import { usePlayerStore } from '../player/playerStore'
import {
  FavoriteButton,
  formatHalfStarRating,
  HalfStarRating,
} from './PreferenceControls'

afterEach(() => {
  cleanup()
})

describe('PreferenceControls 红心与半星评分交互', () => {
  it('formatHalfStarRating 正确格式化 0..=10 为半星文本', () => {
    expect(formatHalfStarRating(0)).toBe('未评分')
    expect(formatHalfStarRating(1)).toBe('0.5')
    expect(formatHalfStarRating(7)).toBe('3.5')
    expect(formatHalfStarRating(9)).toBe('4.5')
    expect(formatHalfStarRating(10)).toBe('5.0')
  })

  it('HalfStarRating 支持点击半星/整星、重点击当前星清零与键盘微调', () => {
    const onChange = vi.fn()
    const { rerender } = render(
      <HalfStarRating value={0} onChange={onChange} ariaLabel="测试曲目评分" />,
    )

    fireEvent.click(screen.getByLabelText('评分为 3.5 星'))
    expect(onChange).toHaveBeenLastCalledWith(7)

    // 再次点击当前已选分值 3.5★（7）应归零清空评分
    rerender(
      <HalfStarRating value={7} onChange={onChange} ariaLabel="测试曲目评分" />,
    )
    fireEvent.click(screen.getByLabelText('评分为 3.5 星'))
    expect(onChange).toHaveBeenLastCalledWith(0)

    // 键盘左右方向键每次增减 0.5 星，Backspace 清零
    const slider = screen.getByRole('slider', { name: '测试曲目评分' })
    fireEvent.keyDown(slider, { key: 'ArrowRight' })
    expect(onChange).toHaveBeenLastCalledWith(8)

    fireEvent.keyDown(slider, { key: 'ArrowLeft' })
    expect(onChange).toHaveBeenLastCalledWith(6)

    fireEvent.keyDown(slider, { key: 'Backspace' })
    expect(onChange).toHaveBeenLastCalledWith(0)
  })

  it('FavoriteButton 独立切换喜欢状态且阻止事件冒泡', () => {
    const parentClick = vi.fn()
    const onToggle = vi.fn()
    render(
      <button type="button" onClick={parentClick}>
        <FavoriteButton
          isFavorite={false}
          onToggle={onToggle}
          label="测试歌曲"
        />
      </button>,
    )

    fireEvent.click(screen.getByLabelText('喜欢 测试歌曲'))
    expect(onToggle).toHaveBeenCalledTimes(1)
    expect(parentClick).not.toHaveBeenCalled()
  })

  it('playerStore.patchTrackPreference 同步更新当前播放列表中的喜欢与评分', () => {
    usePlayerStore.getState().playFromList(
      [
        {
          id: 101,
          title: 'Song A',
          artist: 'Artist A',
          isFavorite: false,
          rating: 0,
        },
        {
          id: 102,
          title: 'Song B',
          artist: 'Artist B',
          isFavorite: false,
          rating: 4,
        },
      ],
      0,
      '全部歌曲',
    )

    usePlayerStore
      .getState()
      .patchTrackPreference(101, { isFavorite: true, rating: 9 })

    const tracks = usePlayerStore.getState().tracks
    expect(tracks[0]?.isFavorite).toBe(true)
    expect(tracks[0]?.rating).toBe(9)
    expect(tracks[1]?.isFavorite).toBe(false)
    expect(tracks[1]?.rating).toBe(4)
  })
})
