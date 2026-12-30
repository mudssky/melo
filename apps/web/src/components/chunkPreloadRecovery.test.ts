import { describe, expect, it, vi } from 'vitest'
import {
  CHUNK_RELOAD_COOLDOWN_MS,
  CHUNK_RELOAD_STORAGE_KEY,
  isChunkLoadError,
  registerChunkPreloadRecovery,
  tryOneShotChunkReload,
} from './chunkPreloadRecovery'

function createMemoryStorage() {
  const map = new Map<string, string>()
  return {
    getItem: (key: string) => map.get(key) ?? null,
    setItem: (key: string, val: string) => {
      map.set(key, val)
    },
  }
}

describe('chunkPreloadRecovery', () => {
  it('identifies Vite dynamic import and chunk load failures accurately', () => {
    expect(
      isChunkLoadError(
        new TypeError(
          'Failed to fetch dynamically imported module: https://melo.local/assets/LibraryMaintenanceModal-abc.js',
        ),
      ),
    ).toBe(true)
    expect(
      isChunkLoadError(new Error('Importing a module script failed.')),
    ).toBe(true)
    expect(isChunkLoadError('ChunkLoadError: Loading chunk 42 failed')).toBe(
      true,
    )
    expect(isChunkLoadError(new Error('Cannot read properties of null'))).toBe(
      false,
    )
    expect(isChunkLoadError(null)).toBe(false)
  })

  it('reloads once and enforces cooldown to prevent infinite reload loops', () => {
    const storage = createMemoryStorage()
    const reload = vi.fn()

    // 首次命中应立即触发刷新并记入时间戳
    expect(tryOneShotChunkReload(storage, reload, 100_000)).toBe(true)
    expect(reload).toHaveBeenCalledTimes(1)
    expect(storage.getItem(CHUNK_RELOAD_STORAGE_KEY)).toBe('100000')

    // 冷却期内再次命中必须拦截，防止死循环
    expect(
      tryOneShotChunkReload(
        storage,
        reload,
        100_000 + CHUNK_RELOAD_COOLDOWN_MS - 1,
      ),
    ).toBe(false)
    expect(reload).toHaveBeenCalledTimes(1)

    // 超过冷却期后允许再次自动恢复
    expect(
      tryOneShotChunkReload(
        storage,
        reload,
        100_000 + CHUNK_RELOAD_COOLDOWN_MS + 1,
      ),
    ).toBe(true)
    expect(reload).toHaveBeenCalledTimes(2)
  })

  it('aborts reload safely when storage throws', () => {
    const brokenStorage = {
      getItem: () => {
        throw new Error('SecurityError')
      },
      setItem: () => {
        throw new Error('SecurityError')
      },
    }
    const reload = vi.fn()
    expect(tryOneShotChunkReload(brokenStorage, reload, 100_000)).toBe(false)
    expect(reload).not.toHaveBeenCalled()
  })

  it('registers and cleans up vite:preloadError listener', () => {
    const addSpy = vi.spyOn(window, 'addEventListener')
    const removeSpy = vi.spyOn(window, 'removeEventListener')
    const cleanup = registerChunkPreloadRecovery()
    expect(addSpy).toHaveBeenCalledWith(
      'vite:preloadError',
      expect.any(Function),
    )
    cleanup()
    expect(removeSpy).toHaveBeenCalledWith(
      'vite:preloadError',
      expect.any(Function),
    )
    addSpy.mockRestore()
    removeSpy.mockRestore()
  })
})
