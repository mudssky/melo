import { fetchSongDetail } from '@/api/library'
import {
  addQueueItems,
  insertQueueItem,
  playQueueIndex,
  selectQueueIndex,
} from '@/api/queue'
import type { PlayerSnapshot, QueueItem } from '@/api/types'
import { localAudioController } from '@/features/player/localAudio'
import { usePlaybackStore } from '@/stores/playbackStore'

/** Play Now 计划：由快照与目标 songId 推导，便于单测。 */
export type PlayNowPlan =
  | { kind: 'play-index'; index: number }
  | { kind: 'add-play' }
  | { kind: 'insert-play'; index: number }

/** 推导计划时用到的快照子集。 */
export type PlayNowSnapshotView = Pick<
  PlayerSnapshot,
  'queue_len' | 'queue_index' | 'current_song'
>

/**
 * 根据当前快照推导 Insert-as-current 的 Play Now 计划。
 *
 * @param snapshot 当前播放快照（或子集）
 * @param songId 要点播的歌曲 ID
 * @returns 执行计划
 */
export function resolvePlayNowPlan(
  snapshot: PlayNowSnapshotView,
  songId: number,
): PlayNowPlan {
  if (
    snapshot.current_song?.song_id === songId &&
    snapshot.queue_index != null
  ) {
    return { kind: 'play-index', index: snapshot.queue_index }
  }
  if (snapshot.queue_len <= 0) {
    return { kind: 'add-play' }
  }
  const index = snapshot.queue_index ?? 0
  return { kind: 'insert-play', index }
}

/**
 * 将库曲目解析为队列项（补 path）。
 *
 * @param songId 歌曲 ID
 * @param title 可选展示标题
 * @returns 队列项
 */
export async function buildQueueItemFromSong(
  songId: number,
  title?: string,
): Promise<QueueItem> {
  const detail = await fetchSongDetail(songId)
  return {
    song_id: songId,
    path: detail.path,
    title: title ?? detail.title,
    duration_seconds: detail.duration_seconds ?? null,
  }
}

/**
 * 按计划调整 daemon 队列，并得到权威快照。
 *
 * @param plan Play Now 计划
 * @param songId 歌曲 ID
 * @param title 可选标题
 * @param activate `'browser'` 只 select；`'server'` 调 play 启动后端扬声器
 * @returns 最新快照
 */
async function applyPlayNowPlan(
  plan: PlayNowPlan,
  songId: number,
  title: string | undefined,
  activate: 'browser' | 'server',
): Promise<PlayerSnapshot> {
  const activateIndex = async (index: number): Promise<PlayerSnapshot> => {
    if (activate === 'browser') {
      return selectQueueIndex(index)
    }
    return playQueueIndex(index)
  }

  switch (plan.kind) {
    case 'play-index':
      return activateIndex(plan.index)
    case 'add-play': {
      const item = await buildQueueItemFromSong(songId, title)
      await addQueueItems([item])
      return activateIndex(0)
    }
    case 'insert-play': {
      const item = await buildQueueItemFromSong(songId, title)
      await insertQueueItem(plan.index, item)
      return activateIndex(plan.index)
    }
    default: {
      const _exhaustive: never = plan
      throw new Error(`未知 Play Now 计划: ${JSON.stringify(_exhaustive)}`)
    }
  }
}

/**
 * 执行 Play Now（Insert-as-current）。
 *
 * 浏览器模式关键顺序（修无声 bug）：
 * 1. **在第一个 await 之前**同步 `loadSong(id, true)`，保留用户点击手势，避免
 *    NotAllowedError 被自动播放策略静默吃掉；
 * 2. 并行/随后更新 daemon 队列（select，不启动服务器扬声器）；
 * 3. applySnapshot 后再次 `loadAndPlay` 校正，失败则抛给 UI。
 *
 * 不修改系统音量或强制改 volume。
 *
 * @param songId 歌曲 ID
 * @param title 可选标题
 * @returns 最新快照
 */
export async function executePlayNow(
  songId: number,
  title?: string,
): Promise<PlayerSnapshot> {
  const store = usePlaybackStore.getState()
  const browserMode = store.mode === 'local'

  // 必须在任何 await 之前：同步阶段仍算用户手势
  if (browserMode) {
    localAudioController.prepareFromUserGesture()
    localAudioController.loadSong(songId, true)
  }

  const plan = resolvePlayNowPlan(store.snapshot, songId)
  const snapshot = await applyPlayNowPlan(
    plan,
    songId,
    title,
    browserMode ? 'browser' : 'server',
  )

  store.applySnapshot(snapshot)
  // 防止紧随其后的 WS/poll 用旧 position 把 UI 感观打回起点
  store.armLocalPositionGuard()

  if (browserMode) {
    const playingId = snapshot.current_song?.song_id ?? songId
    try {
      await localAudioController.loadAndPlay(playingId)
    } catch (error) {
      const hint = localAudioController.getLastPlayError()
      throw new Error(
        hint ?? (error instanceof Error ? error.message : '浏览器播放失败'),
      )
    }
  }

  return snapshot
}
