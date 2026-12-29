import { describe, expect, it, vi } from 'vitest'
import {
  dispatchDesktopMediaAction,
  getDesktopDaemonBaseUrl,
  getDesktopDaemonStatus,
  getDesktopPrefs,
  pickDesktopMusicFolder,
  subscribeDesktopFilesDropped,
  subscribeDesktopMediaActions,
} from './bridge'

describe('desktop bridge (Web browser fallback & media action dispatch)', () => {
  it('浏览器环境下所有桌面 IPC 调用安全降级为 null/空操作', async () => {
    expect(await getDesktopDaemonBaseUrl()).toBeNull()
    expect(await getDesktopDaemonStatus()).toBeNull()
    expect(await getDesktopPrefs()).toBeNull()
    expect(await pickDesktopMusicFolder()).toBeNull()

    const unlistenMedia = await subscribeDesktopMediaActions(vi.fn())
    const unlistenDrop = await subscribeDesktopFilesDropped(vi.fn())
    expect(typeof unlistenMedia).toBe('function')
    expect(typeof unlistenDrop).toBe('function')
    unlistenMedia()
    unlistenDrop()
  })

  it('dispatchDesktopMediaAction 正确映射 6 类系统媒体动作', () => {
    const controls = {
      togglePlay: vi.fn(),
      setPlaying: vi.fn(),
      stepNext: vi.fn(),
      stepPrev: vi.fn(),
    }

    dispatchDesktopMediaAction('play_pause', controls)
    dispatchDesktopMediaAction('play', controls)
    dispatchDesktopMediaAction('pause', controls)
    dispatchDesktopMediaAction('stop', controls)
    dispatchDesktopMediaAction('next', controls)
    dispatchDesktopMediaAction('previous', controls)

    expect(controls.togglePlay).toHaveBeenCalledTimes(1)
    expect(controls.setPlaying).toHaveBeenNthCalledWith(1, true)
    expect(controls.setPlaying).toHaveBeenNthCalledWith(2, false)
    expect(controls.setPlaying).toHaveBeenNthCalledWith(3, false)
    expect(controls.stepNext).toHaveBeenCalledTimes(1)
    expect(controls.stepPrev).toHaveBeenCalledTimes(1)
  })
})
