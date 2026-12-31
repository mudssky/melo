import { act, fireEvent, render, screen } from '@testing-library/react'
import { createRef } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  buildSongArtworkUrl,
  bumpSongArtworkRevision,
  resetSongArtworkRevisions,
} from '../../api/client'
import { AppMotionProvider } from '../../components/MotionPrimitives'
import type { RichLyricLine } from '../../lib/lyrics'
import { fallbackCoverPalette } from './coverPalette'
import { ImmersiveLyricsStage } from './ImmersiveLyricsStage'
import { PlaylistDrawer } from './PlaylistDrawer'
import { type PlayableTrack, usePlayerStore } from './playerStore'
import { resolveImmersiveTheme } from './resolveImmersiveTheme'
import { useSongArtworkRevision } from './useSongArtworkRevision'

const BASE_THEME = resolveImmersiveTheme({
  skinId: 'classic-vinyl',
  appSkinId: 'studio-paper',
  followAppTheme: false,
  bgTone: 'light',
  lyricsAlign: 'center',
  lyricsFontFamily: null,
  lyricsFontWeight: 600,
  palette: fallbackCoverPalette('Melo'),
})

const SAMPLE_TRACK: PlayableTrack = {
  id: 101,
  title: '十年',
  artist: '陈奕迅',
  album: '黑白灰',
  durationSeconds: 205,
}

const BILINGUAL_LINES: RichLyricLine[] = [
  {
    timestampSeconds: 15,
    startTime: 15,
    endTime: 22,
    text: 'If those two words did not tremble',
    translatedText: '如果那两个字没有颤抖',
    words: [],
    isWordSynced: false,
  },
  {
    timestampSeconds: 22,
    startTime: 22,
    endTime: 30,
    text: 'I would not know I hurt',
    translatedText: '我不会发现我难受',
    words: [],
    isWordSynced: false,
  },
]

function ArtworkProbe({ songId }: { songId: number }) {
  const rev = useSongArtworkRevision(songId)
  const url = buildSongArtworkUrl(songId, 'full')
  return (
    <div>
      <span data-testid="rev">{rev}</span>
      <span data-testid="url">{url}</span>
    </div>
  )
}

describe('Player UX Polish', () => {
  beforeEach(() => {
    resetSongArtworkRevisions()
    usePlayerStore.setState({
      tracks: [],
      currentIndex: -1,
      playlistLabel: '测试列表',
      playlistDrawerOpen: false,
      immersiveOpen: false,
      isPlaying: false,
    })
  })

  it('无歌词空状态提供可点击的在线刮削与编辑入口', () => {
    const onScrapeCurrent = vi.fn()
    const onEditCurrentTags = vi.fn()
    render(
      <AppMotionProvider>
        <ImmersiveLyricsStage
          skinId="classic-vinyl"
          current={SAMPLE_TRACK}
          trackAnimKey="101"
          preferenceControlsNode={null}
          lyricsFontFamily={null}
          lyricsFontSize={20}
          lyricsMotion="glow"
          lyricsBlur={1}
          timedLines={[]}
          plainLyrics={null}
          activeLyricIdx={-1}
          activeLineRef={createRef<HTMLButtonElement>()}
          isPlaying={false}
          liveRafActive={false}
          showTranslation
          hasTranslations={false}
          lyricsOffsetSeconds={0}
          userScrolling={false}
          onUserScrollActivity={vi.fn()}
          onResumeAutoScroll={vi.fn()}
          onToggleShowTranslation={vi.fn()}
          onAdjustLyricsOffset={vi.fn()}
          onResetLyricsOffset={vi.fn()}
          onScrapeCurrent={onScrapeCurrent}
          onEditCurrentTags={onEditCurrentTags}
          onSeekTo={vi.fn()}
          theme={BASE_THEME}
        />
      </AppMotionProvider>,
    )

    fireEvent.click(screen.getByRole('button', { name: '在线匹配歌词与封面' }))
    expect(onScrapeCurrent).toHaveBeenCalledTimes(1)

    fireEvent.click(screen.getByRole('button', { name: '编辑歌曲信息' }))
    expect(onEditCurrentTags).toHaveBeenCalledTimes(1)
  })

  it('歌词舞台支持手翻回正胶囊、译文开关、时间偏移跳转与快捷换歌词', () => {
    const onResumeAutoScroll = vi.fn()
    const onToggleShowTranslation = vi.fn()
    const onAdjustLyricsOffset = vi.fn()
    const onResetLyricsOffset = vi.fn()
    const onSeekTo = vi.fn()
    const onScrapeCurrent = vi.fn()

    const { rerender } = render(
      <AppMotionProvider>
        <ImmersiveLyricsStage
          skinId="classic-vinyl"
          current={SAMPLE_TRACK}
          trackAnimKey="101"
          preferenceControlsNode={null}
          lyricsFontFamily={null}
          lyricsFontSize={20}
          lyricsMotion="glow"
          lyricsBlur={1}
          timedLines={BILINGUAL_LINES}
          plainLyrics={null}
          activeLyricIdx={0}
          activeLineRef={createRef<HTMLButtonElement>()}
          isPlaying
          liveRafActive={false}
          showTranslation
          hasTranslations
          lyricsOffsetSeconds={0.5}
          userScrolling
          onUserScrollActivity={vi.fn()}
          onResumeAutoScroll={onResumeAutoScroll}
          onToggleShowTranslation={onToggleShowTranslation}
          onAdjustLyricsOffset={onAdjustLyricsOffset}
          onResetLyricsOffset={onResetLyricsOffset}
          onScrapeCurrent={onScrapeCurrent}
          onEditCurrentTags={vi.fn()}
          onSeekTo={onSeekTo}
          theme={BASE_THEME}
        />
      </AppMotionProvider>,
    )

    // 译文默认展示
    expect(screen.getByText('如果那两个字没有颤抖')).toBeTruthy()
    // 手动滚动时浮出「回到当前歌词」按钮
    fireEvent.click(screen.getByRole('button', { name: '回到当前歌词' }))
    expect(onResumeAutoScroll).toHaveBeenCalledTimes(1)

    // 点击第二行歌词时自动扣减 +0.5s 偏移量（22 - 0.5 = 21.5）
    fireEvent.click(
      screen.getByRole('button', { name: /I would not know I hurt/i }),
    )
    expect(onSeekTo).toHaveBeenCalledWith(21.5)

    // 偏移微调、归零、译文切换与换歌词按钮回调
    fireEvent.click(screen.getByRole('button', { name: '歌词提前 0.5 秒' }))
    expect(onAdjustLyricsOffset).toHaveBeenCalledWith(0.5)
    fireEvent.click(screen.getByRole('button', { name: '重置歌词时间偏移' }))
    expect(onResetLyricsOffset).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: /译/i }))
    expect(onToggleShowTranslation).toHaveBeenCalledTimes(1)
    fireEvent.click(screen.getByRole('button', { name: '换歌词' }))
    expect(onScrapeCurrent).toHaveBeenCalledTimes(1)

    // 关闭译文后不再渲染译文行
    rerender(
      <AppMotionProvider>
        <ImmersiveLyricsStage
          skinId="classic-vinyl"
          current={SAMPLE_TRACK}
          trackAnimKey="101"
          preferenceControlsNode={null}
          lyricsFontFamily={null}
          lyricsFontSize={20}
          lyricsMotion="glow"
          lyricsBlur={1}
          timedLines={BILINGUAL_LINES}
          plainLyrics={null}
          activeLyricIdx={0}
          activeLineRef={createRef<HTMLButtonElement>()}
          isPlaying
          liveRafActive={false}
          showTranslation={false}
          hasTranslations
          lyricsOffsetSeconds={0}
          userScrolling={false}
          onUserScrollActivity={vi.fn()}
          onResumeAutoScroll={onResumeAutoScroll}
          onToggleShowTranslation={onToggleShowTranslation}
          onAdjustLyricsOffset={onAdjustLyricsOffset}
          onResetLyricsOffset={onResetLyricsOffset}
          onScrapeCurrent={onScrapeCurrent}
          onEditCurrentTags={vi.fn()}
          onSeekTo={onSeekTo}
          theme={BASE_THEME}
        />
      </AppMotionProvider>,
    )
    expect(screen.queryByText('如果那两个字没有颤抖')).toBeNull()
  })

  it('PlaylistDrawer 清空需二次确认防误触，且队列 >= 8 首时支持筛选保留原索引', () => {
    const tracks: PlayableTrack[] = Array.from({ length: 9 }, (_, i) => ({
      id: 1000 + i,
      title: i === 7 ? '青花瓷' : `测试曲目 ${i + 1}`,
      artist: i === 7 ? '周杰伦' : '未知艺人',
      durationSeconds: 200,
    }))
    usePlayerStore.setState({
      tracks,
      currentIndex: 0,
      playlistLabel: '精选',
      playlistDrawerOpen: true,
    })

    render(
      <AppMotionProvider>
        <PlaylistDrawer />
      </AppMotionProvider>,
    )

    // 队列 >= 8 首时展示筛选框并可过滤
    const filterInput = screen.getByLabelText('筛选当前播放列表')
    fireEvent.change(filterInput, { target: { value: '青花瓷' } })
    expect(screen.getByText(/命中 1 首/)).toBeTruthy()

    // 首次点击清空仅进入确认态，不清空队列
    fireEvent.click(screen.getByRole('button', { name: '清空当前播放列表' }))
    expect(usePlayerStore.getState().tracks).toHaveLength(9)
    expect(
      screen.getByRole('button', { name: '确认清空当前播放列表' }),
    ).toBeTruthy()

    // 二次点击真正清空队列
    fireEvent.click(
      screen.getByRole('button', { name: '确认清空当前播放列表' }),
    )
    expect(usePlayerStore.getState().tracks).toHaveLength(0)
  })

  it('useSongArtworkRevision 在封面版本递增后即时刷新订阅组件与 URL，且 patchTrackMetadata 同步当前队列', () => {
    render(<ArtworkProbe songId={42} />)
    expect(screen.getByTestId('rev').textContent).toBe('0')
    expect(screen.getByTestId('url').textContent).not.toContain('v=')

    let nextRev = 0
    act(() => {
      nextRev = bumpSongArtworkRevision(42)
    })
    expect(screen.getByTestId('rev').textContent).toBe(String(nextRev))
    expect(screen.getByTestId('url').textContent).toContain(`v=${nextRev}`)

    usePlayerStore.setState({
      tracks: [SAMPLE_TRACK],
      currentIndex: 0,
    })
    usePlayerStore.getState().patchTrackMetadata(101, {
      title: '十年 (Live)',
      album: '黑白灰 20周年',
    })
    expect(usePlayerStore.getState().tracks[0]?.title).toBe('十年 (Live)')
    expect(usePlayerStore.getState().tracks[0]?.album).toBe('黑白灰 20周年')
  })
})
