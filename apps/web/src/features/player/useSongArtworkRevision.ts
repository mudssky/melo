import { useCallback, useSyncExternalStore } from 'react'
import {
  getSongArtworkRevision,
  subscribeSongArtworkRevision,
} from '../../api/client'

/**
 * 订阅指定歌曲的封面缓存版本号，在刮削或手工替换封面后即时驱动播放页、动态色板与底栏缩略图刷新。
 *
 * # 参数
 * - `songId`：歌曲 ID（空值返回全局版本号）
 *
 * # 返回值
 * - `number`：当前生效版本号
 */
export function useSongArtworkRevision(songId?: number | null): number {
  const getSnapshot = useCallback(
    () => getSongArtworkRevision(songId),
    [songId],
  )
  return useSyncExternalStore(
    subscribeSongArtworkRevision,
    getSnapshot,
    () => 0,
  )
}
