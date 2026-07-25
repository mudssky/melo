#!/usr/bin/env node
/**
 * 将根 crate 构建出的 melo 二进制复制为 Tauri externalBin 所需的目标三元组文件名。
 *
 * 用法：
 *   node scripts/prepare-desktop-sidecar.cjs
 *   node scripts/prepare-desktop-sidecar.cjs --release
 *   node scripts/prepare-desktop-sidecar.cjs --skip-build
 */

const { spawnSync } = require('node:child_process')
const { copyFileSync, existsSync, mkdirSync } = require('node:fs')
const { join } = require('node:path')

const rootDir = join(__dirname, '..')
const release = process.argv.includes('--release')
const skipBuild = process.argv.includes('--skip-build')
const profile = release ? 'release' : 'debug'

/**
 * 解析当前 rustc host 三元组。
 *
 * @returns {string} 例如 aarch64-apple-darwin
 */
function hostTriple() {
  const result = spawnSync('rustc', ['-vV'], {
    encoding: 'utf8',
    cwd: rootDir,
  })
  if (result.status !== 0) {
    throw new Error(`rustc -vV failed: ${result.stderr || result.stdout}`)
  }
  const match = /host:\s+(\S+)/.exec(result.stdout)
  if (!match) {
    throw new Error('unable to parse rustc host triple')
  }
  return match[1]
}

/**
 * 可选地构建 melo，再拷贝到 src-tauri/binaries。
 *
 * @returns {void}
 */
function main() {
  if (!skipBuild) {
    const args = ['build', '--bin', 'melo']
    if (release) {
      args.push('--release')
    }
    console.log(`[desktop] cargo ${args.join(' ')}`)
    const build = spawnSync('cargo', args, {
      cwd: rootDir,
      stdio: 'inherit',
    })
    if (build.status !== 0) {
      process.exit(build.status ?? 1)
    }
  }

  const triple = hostTriple()
  const isWindows = triple.includes('windows')
  const sourceName = isWindows ? 'melo.exe' : 'melo'
  const targetName = isWindows ? `melo-${triple}.exe` : `melo-${triple}`

  const sourcePath = join(rootDir, 'target', profile, sourceName)
  const binariesDir = join(rootDir, 'src-tauri', 'binaries')
  const targetPath = join(binariesDir, targetName)

  if (!existsSync(sourcePath)) {
    throw new Error(
      `missing built binary: ${sourcePath}\nrun cargo build first or drop --skip-build`,
    )
  }

  mkdirSync(binariesDir, { recursive: true })
  copyFileSync(sourcePath, targetPath)
  console.log(`[desktop] copied ${sourcePath} -> ${targetPath}`)
}

try {
  main()
} catch (error) {
  console.error(`[desktop] ${error instanceof Error ? error.message : error}`)
  process.exit(1)
}
