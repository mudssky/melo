import { create } from 'zustand'
import type { ScrapePreviewPlaybackSnapshot } from './playerStore'

/** 沉浸播放页实景预览的刮削草稿（纯前端临时覆盖，绝不提前写入数据库或主队列）。 */
export interface ScrapePreviewDraft {
  songId: number
  sourceLabel: string
  candidateIndex: number
  totalCandidates: number
  title: string
  artist: string
  album: string | null
  coverDataUrl: string | null
  applyCover: boolean
  lyricsText: string | null
  lyricsFormat: string | null
  applyLyrics: boolean
  canSave: boolean
  busy?: boolean
}

export type ScrapePreviewCompareMode = 'new' | 'original'

export interface ScrapePreviewHandlers {
  onStepCandidate: (delta: -1 | 1) => void
  onReturnToModal: () => void
  onSaveFromPreview: () => void
  onExitPreview: () => void
}

interface ScrapePreviewStoreState {
  active: boolean
  draft: ScrapePreviewDraft | null
  compareMode: ScrapePreviewCompareMode
  playbackSnapshot: ScrapePreviewPlaybackSnapshot | null
  handlers: ScrapePreviewHandlers | null

  startPreview: (params: {
    draft: ScrapePreviewDraft
    playbackSnapshot: ScrapePreviewPlaybackSnapshot
    handlers: ScrapePreviewHandlers
  }) => void
  updateDraft: (draft: ScrapePreviewDraft) => void
  setCompareMode: (mode: ScrapePreviewCompareMode) => void
  toggleCompareMode: () => void
  stepCandidate: (delta: -1 | 1) => void
  returnToModal: () => void
  saveFromPreview: () => void
  exitPreview: () => void
  clearPreview: () => void
}

export const useScrapePreviewStore = create<ScrapePreviewStoreState>(
  (set, get) => ({
    active: false,
    draft: null,
    compareMode: 'new',
    playbackSnapshot: null,
    handlers: null,

    startPreview: ({ draft, playbackSnapshot, handlers }) => {
      set({
        active: true,
        draft,
        compareMode: 'new',
        playbackSnapshot,
        handlers,
      })
    },

    updateDraft: (draft) => {
      if (!get().active) return
      set({ draft })
    },

    setCompareMode: (compareMode) => {
      set({ compareMode })
    },

    toggleCompareMode: () => {
      set((prev) => ({
        compareMode: prev.compareMode === 'new' ? 'original' : 'new',
      }))
    },

    stepCandidate: (delta) => {
      get().handlers?.onStepCandidate(delta)
    },

    returnToModal: () => {
      const fn = get().handlers?.onReturnToModal
      if (fn) {
        fn()
      } else {
        set({
          active: false,
          draft: null,
          compareMode: 'new',
          playbackSnapshot: null,
          handlers: null,
        })
      }
    },

    saveFromPreview: () => {
      get().handlers?.onSaveFromPreview()
    },

    exitPreview: () => {
      const fn = get().handlers?.onExitPreview
      if (fn) {
        fn()
      } else {
        set({
          active: false,
          draft: null,
          compareMode: 'new',
          playbackSnapshot: null,
          handlers: null,
        })
      }
    },

    clearPreview: () => {
      set({
        active: false,
        draft: null,
        compareMode: 'new',
        playbackSnapshot: null,
        handlers: null,
      })
    },
  }),
)
