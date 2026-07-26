import { createRequire } from 'node:module'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

import { afterEach, describe, expect, it, vi } from 'vitest'

const require = createRequire(import.meta.url)
const currentDir = path.dirname(fileURLToPath(import.meta.url))
const repoRoot = path.resolve(currentDir, '../..')
const wrapper = require('../../bin/melo-dev.cjs') as {
  buildChildEnv: (
    env: Record<string, string>,
    rootPath: string,
  ) => Record<string, string>
  resolveBinaryPath: (
    env: Record<string, string>,
    platform: NodeJS.Platform,
    homeDir: string,
  ) => string
  run: (
    args: string[],
    options: {
      cwd?: string
      env: Record<string, string>
      homeDir: string
      platform: NodeJS.Platform
      repoRoot: string
      spawnSyncImpl: ReturnType<typeof vi.fn>
    },
  ) => number
}

describe('melo dev wrapper', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('injects the repo config when MELO_CONFIG is missing', () => {
    const env = wrapper.buildChildEnv({}, repoRoot)

    expect(env.MELO_CONFIG).toBe(path.join(repoRoot, 'config.dev.toml'))
  })

  it('preserves a caller-provided MELO_CONFIG override', () => {
    const env = wrapper.buildChildEnv(
      { MELO_CONFIG: 'D:/tmp/custom-melo-config.toml' },
      repoRoot,
    )

    expect(env.MELO_CONFIG).toBe('D:/tmp/custom-melo-config.toml')
  })

  it('resolves the cargo-installed binary from CARGO_HOME on Windows', () => {
    const cargoHome = 'D:/tools/cargo-home'
    const binary = wrapper.resolveBinaryPath(
      { CARGO_HOME: cargoHome },
      'win32',
      'C:/Users/dev',
    )

    // 实现走宿主 path.resolve/join；断言与之一致，避免非 Windows 开发机假失败
    expect(binary).toBe(path.join(path.resolve(cargoHome), 'bin', 'melo.exe'))
  })

  it('spawns the installed binary from the caller cwd with forwarded args', () => {
    const spawnSyncImpl = vi.fn(() => ({ status: 0 }))

    const exitCode = wrapper.run(['status'], {
      cwd: 'D:/Music/Aimer',
      env: {},
      homeDir: 'C:/Users/dev',
      platform: 'win32',
      repoRoot,
      spawnSyncImpl,
    })

    expect(exitCode).toBe(0)
    expect(spawnSyncImpl).toHaveBeenCalledWith(
      path.join('C:/Users/dev', '.cargo', 'bin', 'melo.exe'),
      ['status'],
      expect.objectContaining({
        cwd: 'D:/Music/Aimer',
        stdio: 'inherit',
        env: expect.objectContaining({
          MELO_CONFIG: path.join(repoRoot, 'config.dev.toml'),
        }),
      }),
    )
  })
})
