import { create } from 'zustand'
import type { ConnectionMode, DesktopUpdateInfo } from './bridge'

export interface DesktopOfflineState {
  /** 当前数据源模式（本机独立 vs 远端服务端）。 */
  connectionMode: ConnectionMode
  /** 当前激活的远端 Profile ID。 */
  activeProfileId: string | null
  /** 当前激活的远端 Profile 展示名。 */
  activeProfileName: string | null
  /** 远端服务端不可达时自动进入「离线只读听歌模式」。 */
  offlineMode: boolean
  /** 本地待补报的离线听歌事件条数。 */
  pendingPlayEventsCount: number
  /** 启动静默检查发现的新版本信息（无更新或未配置时为 `null`）。 */
  availableUpdate: DesktopUpdateInfo | null

  setConnectionContext: (ctx: {
    connectionMode: ConnectionMode
    activeProfileId: string | null
    activeProfileName: string | null
  }) => void
  setOfflineMode: (offline: boolean) => void
  setPendingPlayEventsCount: (count: number) => void
  setAvailableUpdate: (info: DesktopUpdateInfo | null) => void
}

/**
 * 桌面端远端连接与离线只读状态存储：
 * - 追踪当前是本机独立模式还是远端自托管模式；
 * - 远端不可达时自动降级为「离线只读听歌模式」，禁用依赖服务端的写操作并提示待补报条数。
 */
export const useDesktopOfflineStore = create<DesktopOfflineState>((set) => ({
  connectionMode: 'local',
  activeProfileId: null,
  activeProfileName: null,
  offlineMode: false,
  pendingPlayEventsCount: 0,
  availableUpdate: null,

  setConnectionContext: (ctx) =>
    set({
      connectionMode: ctx.connectionMode,
      activeProfileId: ctx.activeProfileId,
      activeProfileName: ctx.activeProfileName,
      offlineMode: ctx.connectionMode === 'local' ? false : undefined,
    }),
  setOfflineMode: (offline) => set({ offlineMode: offline }),
  setPendingPlayEventsCount: (count) =>
    set({ pendingPlayEventsCount: Math.max(0, count) }),
  setAvailableUpdate: (info) => set({ availableUpdate: info }),
}))

/**
 * 判断当前是否处于「远端离线只读态」（点赞、评分、歌单编辑与标签写回应置灰禁用）。
 *
 * # 参数
 * - `state`：连接模式与离线标记
 *
 * # 返回值
 * - `boolean`：远端模式且离线时返回 `true`
 */
export function isWriteActionBlockedOffline(state: {
  connectionMode: ConnectionMode
  offlineMode: boolean
}): boolean {
  return state.connectionMode === 'remote' && state.offlineMode
}
