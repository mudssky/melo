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
    store.setConnectionDiagnostic({
      ok: false,
      code: 'cors_blocked',
      summary: '服务端拦截了桌面端跨域请求（HTTP 403）',
      detail: 'detail',
      suggestion: 'suggestion',
      cors_config_snippet: null,
      http_status: 403,
      server_version: '2.4.1',
      latency_ms: 10,
      auth_required: null,
      cors_ok: false,
    })
    expect(useDesktopOfflineStore.getState().offlineMode).toBe(true)
    expect(useDesktopOfflineStore.getState().connectionDiagnostic?.code).toBe(
      'cors_blocked',
    )

    store.setConnectionContext({
      connectionMode: 'local',
      activeProfileId: null,
      activeProfileName: null,
    })
    expect(useDesktopOfflineStore.getState().offlineMode).toBe(false)
    expect(useDesktopOfflineStore.getState().connectionDiagnostic).toBeNull()
  })
})
