#!/usr/bin/env node
/**
 * 将根 crate 构建出的 melo 二进制复制为 Tauri externalBin 所需的目标三元组文件名。
 *
 * 用法：
 *   node scripts/prepare-desktop-sidecar.cjs
 *   node scripts/prepare-desktop-sidecar.cjs --release
 *   node scripts/prepare-desktop-sidecar.cjs --profile release-fast
 *   node scripts/prepare-desktop-sidecar.cjs --skip-build
 *   node scripts/prepare-desktop-sidecar.cjs --ensure   # 已有 triple 文件则跳过
 */

const { spawnSync } = require('node:child_process')
const { copyFileSync, existsSync, mkdirSync, chmodSync } = require('node:fs')
const { join } = require('node:path')

const rootDir = join(__dirname, '..')
const release = process.argv.includes('--release')
const skipBuild = process.argv.includes('--skip-build')
const ensureOnly = process.argv.includes('--ensure')

/**
 * 解析 CLI 传入的 Cargo profile（支持 `--profile <name>` / `--profile=<name>` / `--release`）。
 *
 * @param {string[]} argv
 * @returns {string}
 */
function resolveProfile(argv) {
  const inline = argv.find((arg) => arg.startsWith('--profile='))
  if (inline) {
    const val = inline.slice('--profile='.length).trim()
    if (val) return val
  }
  const idx = argv.indexOf('--profile')
  if (idx !== -1 && argv[idx + 1] && !argv[idx + 1].startsWith('-')) {
    return argv[idx + 1].trim()
  }
  return release ? 'release' : 'debug'
}

const profile = resolveProfile(process.argv.slice(2))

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
 * 解析源/目标路径。
 *
 * @returns {{ triple: string, sourcePath: string, targetPath: string, binariesDir: string }}
 */
function resolvePaths() {
  const triple = hostTriple()
  const isWindows = triple.includes('windows')
  const sourceName = isWindows ? 'melo.exe' : 'melo'
  const targetName = isWindows ? `melo-${triple}.exe` : `melo-${triple}`
  const sourcePath = join(rootDir, 'target', profile, sourceName)
  const binariesDir = join(rootDir, 'src-tauri', 'binaries')
  const targetPath = join(binariesDir, targetName)
  return { triple, sourcePath, targetPath, binariesDir }
}

/**
 * 可选地构建 melo，再拷贝到 src-tauri/binaries。
 *
 * @returns {void}
 */
function main() {
  const { triple, sourcePath, targetPath, binariesDir } = resolvePaths()

  if (ensureOnly && existsSync(targetPath)) {
    console.log(`[desktop] ensure ok: ${targetPath}`)
    return
  }

  if (!skipBuild) {
    const args = ['build', '--bin', 'melo']
    if (profile === 'release') {
      args.push('--release')
    } else if (profile !== 'debug') {
      args.push('--profile', profile)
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

  if (!existsSync(sourcePath)) {
    throw new Error(
      `missing built binary: ${sourcePath}\nrun cargo build first or drop --skip-build`,
    )
  }

  mkdirSync(binariesDir, { recursive: true })
  copyFileSync(sourcePath, targetPath)
  try {
    // 保证可执行（从 copy 继承通常已可；显式一下）
    chmodSync(targetPath, 0o755)
  } catch {
    // Windows 等可忽略
  }
  console.log(`[desktop] host triple=${triple}`)
  console.log(`[desktop] copied ${sourcePath} -> ${targetPath}`)
}

try {
  main()
} catch (error) {
  console.error(`[desktop] ${error instanceof Error ? error.message : error}`)
  process.exit(1)
}
