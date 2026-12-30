import { fireEvent, render } from '@testing-library/react'
import { describe, expect, it } from 'vitest'
import { PlaylistCoverCollage } from './PlaylistCoverCollage'

describe('PlaylistCoverCollage', () => {
  it('prefers custom cover over song collage and falls back gracefully on error', () => {
    const { container } = render(
      <PlaylistCoverCollage
        name="夏日精选"
        kind="static"
        customCoverUrl="/api/playlists/夏日精选/cover?v=abc"
        coverSongIds={[1, 2, 3, 4]}
      />,
    )

    expect(
      container.querySelector('[data-collage-layout="custom"]'),
    ).toBeTruthy()
    const customImg = container.querySelector('img')
    expect(customImg?.getAttribute('loading')).toBe('lazy')
    expect(customImg?.getAttribute('decoding')).toBe('async')

    // 自定义封面加载失败时自动降级到 4 图四宫格拼贴
    if (customImg) fireEvent.error(customImg)
    expect(
      container.querySelector('[data-collage-layout="grid-4"]'),
    ).toBeTruthy()
    expect(container.querySelectorAll('img')).toHaveLength(4)
  })

  it('renders adaptive layouts for 4, 3, 2, 1, and 0 song covers', () => {
    const { container, rerender } = render(
      <PlaylistCoverCollage
        name="动漫 OST"
        kind="folder"
        coverSongIds={[11, 12, 13, 14]}
      />,
    )
    expect(
      container.querySelector('[data-collage-layout="grid-4"]'),
    ).toBeTruthy()

    rerender(
      <PlaylistCoverCollage
        name="动漫 OST"
        kind="folder"
        coverSongIds={[11, 12, 13]}
      />,
    )
    expect(
      container.querySelector('[data-collage-layout="split-3"]'),
    ).toBeTruthy()

    rerender(
      <PlaylistCoverCollage
        name="动漫 OST"
        kind="folder"
        coverSongIds={[11, 12]}
      />,
    )
    expect(
      container.querySelector('[data-collage-layout="split-2"]'),
    ).toBeTruthy()

    rerender(
      <PlaylistCoverCollage
        name="动漫 OST"
        kind="folder"
        coverSongIds={[11]}
      />,
    )
    expect(
      container.querySelector('[data-collage-layout="single"]'),
    ).toBeTruthy()

    rerender(
      <PlaylistCoverCollage name="动漫 OST" kind="folder" coverSongIds={[]} />,
    )
    expect(
      container.querySelector('[data-collage-layout="fallback"]'),
    ).toBeTruthy()
  })
})
