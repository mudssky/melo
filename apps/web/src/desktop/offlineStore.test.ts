import { describe, expect, it } from 'vitest'
import {
  isWriteActionBlockedOffline,
  useDesktopOfflineStore,
} from './offlineStore'

describe('desktop offlineStore & read-only degradation guard', () => {
  it('仅在远端模式且服务端不可达时拦截写操作', () => {
    expect(
      isWriteActionBlockedOffline({
        connectionMode: 'local',
        offlineMode: false,
      }),
    ).toBe(false)
    expect(
      isWriteActionBlockedOffline({
        connectionMode: 'local',
        offlineMode: true,
      }),
    ).toBe(false)
    expect(
      isWriteActionBlockedOffline({
        connectionMode: 'remote',
        offlineMode: false,
      }),
    ).toBe(false)
    expect(
      isWriteActionBlockedOffline({
        connectionMode: 'remote',
        offlineMode: true,
      }),
    ).toBe(true)
  })

  it('切回本机独立模式时自动退出离线只读态', () => {
    const store = useDesktopOfflineStore.getState()
    store.setConnectionContext({
      connectionMode: 'remote',
      activeProfileId: 'srv-home-nas',
      activeProfileName: '家庭 NAS',
    })
    store.setOfflineMode(true)
    expect(useDesktopOfflineStore.getState().offlineMode).toBe(true)

    store.setConnectionContext({
      connectionMode: 'local',
      activeProfileId: null,
      activeProfileName: null,
    })
    expect(useDesktopOfflineStore.getState().offlineMode).toBe(false)
  })
})
