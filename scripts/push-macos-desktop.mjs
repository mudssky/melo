#!/usr/bin/env node
/**
 * 从当前开发机将工作区增量同步到 macOS 构建机，快速构建深度 ad-hoc 签名的 `Melo.app`，
 * 并原子安装（含精准去隔离与签名校验）到本机或另一台目标 Mac。
 *
 * 用法示例：
 *   # 单 Mac 自编自装（增量 1-2 分钟）
 *   pnpm desktop:push-mac -- --build-host my-macbook
 *
 *   # 常驻 Mac 构建机编译 → 通过本机 SSH 管道推送至目标 MacBook（无需两台 Mac 互信）
 *   pnpm desktop:push-mac -- --build-host my-mac-builder --target-host my-macbook
 *
 *   # 仅改了 Web 前端或 src-tauri 壳，跳过重编 melo sidecar（30 秒级）
 *   pnpm desktop:push-mac -- --build-host my-mac-builder --target-host my-macbook --skip-sidecar
 *
 * 环境变量（命令行参数优先级高于环境变量）：
 *   MELO_MAC_BUILD_HOST   macOS 构建机 SSH 主机名
 *   MELO_MAC_TARGET_HOST  目标安装 Mac SSH 主机名（默认等于构建机）
 *   MELO_MAC_BUILD_DIR    构建机持久化缓存目录（默认 ~/Library/Caches/melo-dev-build）
 *   MELO_MAC_APP_DIR      目标安装目录（默认 /Applications）
 */

import { spawn, spawnSync } from 'node:child_process'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

export const DEFAULT_REMOTE_DIR = '~/Library/Caches/melo-dev-build'
export const DEFAULT_APP_DIR = '/Applications'
export const DEFAULT_SIDECAR_PROFILE = 'release-fast'

/** 同步源码时排除的目录/文件（在构建机侧保留增量编译缓存与已有 sidecar）。 */
export const RSYNC_EXCLUDES = [
  '.git',
  '.trellis',
  '.fernflow',
  'target',
  'src-tauri/target',
  'src-tauri/binaries',
  'node_modules',
  'apps/web/node_modules',
  'apps/web/dist',
  'local',
  'dist-cli',
  'dist-release',
  'dist-manifests',
  'release-artifacts',
]

const REMOTE_PATH_BOOTSTRAP =
  'export PATH="$HOME/.cargo/bin:$HOME/.local/share/mise/shims:$HOME/.local/share/pnpm:/opt/homebrew/bin:/usr/local/bin:$PATH"\nexport CARGO_PROFILE_RELEASE_STRIP=none\nexport CARGO_PROFILE_RELEASE_FAST_STRIP=none'

/**
 * POSIX 单引号安全转义。
 *
 * @param {string} value
 * @returns {string}
 */
export function shellQuote(value) {
  return `'${String(value).replace(/'/g, "'\\''")}'`
}

/**
 * 将支持 `~/` 前缀的远端路径转为双引号内安全的 Shell 表达式。
 *
 * @param {string} remotePath
 * @returns {string}
 */
export function toRemoteShellPath(remotePath) {
  if (remotePath === '~') {
    return '"$HOME"'
  }
  if (remotePath.startsWith('~/')) {
    return `"$HOME/"${shellQuote(remotePath.slice(2))}`
  }
  return shellQuote(remotePath)
}

/**
 * 解析 CLI 参数与环境变量。
 *
 * @param {string[]} argv
 * @param {NodeJS.ProcessEnv} [env=process.env]
 * @returns {{
 *   help: boolean,
 *   buildHost: string,
 *   targetHost: string,
 *   remoteDir: string,
 *   appDir: string,
 *   profile: 'release-fast' | 'release',
 *   skipSidecar: boolean,
 *   noRestart: boolean,
 *   dryRun: boolean,
 * }}
 */
export function parsePushMacArgs(argv, env = process.env) {
  const args = argv.filter((item) => item !== '--')
  let help = false
  let buildHost = (env.MELO_MAC_BUILD_HOST ?? '').trim()
  let targetHost = (env.MELO_MAC_TARGET_HOST ?? '').trim()
  let remoteDir = (env.MELO_MAC_BUILD_DIR ?? DEFAULT_REMOTE_DIR).trim()
  let appDir = (env.MELO_MAC_APP_DIR ?? DEFAULT_APP_DIR).trim()
  let profile = DEFAULT_SIDECAR_PROFILE
  let skipSidecar = false
  let noRestart = false
  let dryRun = false

  const readValue = (index, flag) => {
    const val = args[index + 1]
    if (!val || val.startsWith('-')) {
      throw new Error(`Missing value for ${flag}`)
    }
    return val.trim()
  }

  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i]
    if (arg === '-h' || arg === '--help') {
      help = true
    } else if (arg === '--build-host') {
      buildHost = readValue(i, arg)
      i += 1
    } else if (arg.startsWith('--build-host=')) {
      buildHost = arg.slice('--build-host='.length).trim()
    } else if (arg === '--target-host') {
      targetHost = readValue(i, arg)
      i += 1
    } else if (arg.startsWith('--target-host=')) {
      targetHost = arg.slice('--target-host='.length).trim()
    } else if (arg === '--remote-dir') {
      remoteDir = readValue(i, arg)
      i += 1
    } else if (arg.startsWith('--remote-dir=')) {
      remoteDir = arg.slice('--remote-dir='.length).trim()
    } else if (arg === '--app-dir') {
      appDir = readValue(i, arg)
      i += 1
    } else if (arg.startsWith('--app-dir=')) {
      appDir = arg.slice('--app-dir='.length).trim()
    } else if (arg === '--profile') {
      profile = readValue(i, arg)
      i += 1
    } else if (arg.startsWith('--profile=')) {
      profile = arg.slice('--profile='.length).trim()
    } else if (arg === '--skip-sidecar') {
      skipSidecar = true
    } else if (arg === '--no-restart') {
      noRestart = true
    } else if (arg === '--dry-run') {
      dryRun = true
    } else {
      throw new Error(`Unknown option: ${arg}`)
    }
  }

  if (!help) {
    if (!buildHost) {
      throw new Error(
        'Missing macOS build host: pass --build-host <ssh-host> or set MELO_MAC_BUILD_HOST',
      )
    }
    if (profile !== 'release-fast' && profile !== 'release') {
      throw new Error(
        `Invalid --profile "${profile}": expected "release-fast" or "release"`,
      )
    }
    if (!remoteDir) {
      throw new Error('Remote build directory cannot be empty')
    }
    if (!appDir) {
      throw new Error('Target app directory cannot be empty')
    }
  }

  const resolvedTargetHost = targetHost || buildHost
  return {
    help,
    buildHost,
    targetHost: resolvedTargetHost,
    remoteDir,
    appDir,
    profile: /** @type {'release-fast' | 'release'} */ (profile),
    skipSidecar,
    noRestart,
    dryRun,
  }
}

/**
 * 构造远端安装与原子替换 Shell 片段（使用 `ditto` 保留签名与资源分叉，精准清理 `com.apple.quarantine`）。
 *
 * @param {{ sourceExpr: string, appDir: string, noRestart: boolean }} opts
 * @returns {string}
 */
function buildAtomicInstallSnippet({ sourceExpr, appDir, noRestart }) {
  const quotedAppDir = toRemoteShellPath(appDir)
  const quitLines = noRestart
    ? []
    : [
        'osascript -e \'tell application "Melo" to quit\' 2>/dev/null || true',
        'sleep 0.6',
        'pkill -x melo-desktop 2>/dev/null || true',
        'pkill -f "$TARGET_APP/Contents/MacOS/melo" 2>/dev/null || true',
      ]
  const launchLines = noRestart ? [] : ['open -a "$TARGET_APP"']

  return [
    `APP_DIR=${quotedAppDir}`,
    'TARGET_APP="$APP_DIR/Melo.app"',
    'STAGED_APP="$APP_DIR/Melo.app.new"',
    'rm -rf "$STAGED_APP"',
    `ditto ${sourceExpr} "$STAGED_APP"`,
    ...quitLines,
    'rm -rf "$TARGET_APP"',
    'mv "$STAGED_APP" "$TARGET_APP"',
    'xattr -rd com.apple.quarantine "$TARGET_APP" 2>/dev/null || true',
    'codesign --verify --deep --strict "$TARGET_APP"',
    ...launchLines,
    'echo "[push-macos-desktop] installed and verified: $TARGET_APP"',
  ].join('\n')
}

/**
 * 生成完整的同步、构建、签名验证与安装执行计划（纯函数，便于 `--dry-run` 与单元测试）。
 *
 * @param {ReturnType<typeof parsePushMacArgs>} options
 * @param {string} repoRoot
 */
export function buildPushMacPlan(options, repoRoot) {
  const remoteDirExpr = toRemoteShellPath(options.remoteDir)
  const rsyncArgs = [
    '-az',
    '--delete',
    ...RSYNC_EXCLUDES.flatMap((pattern) => ['--exclude', pattern]),
    `${repoRoot.replace(/\/+$/, '')}/`,
    `${options.buildHost}:${options.remoteDir}/`,
  ]

  const sidecarCmd = options.skipSidecar
    ? 'node scripts/prepare-desktop-sidecar.cjs --ensure'
    : `node scripts/prepare-desktop-sidecar.cjs --profile ${shellQuote(options.profile)}`

  const sameHost = options.buildHost === options.targetHost

  const buildLines = [
    'set -euo pipefail',
    REMOTE_PATH_BOOTSTRAP,
    `REMOTE_DIR=${remoteDirExpr}`,
    'mkdir -p "$REMOTE_DIR"',
    'cd "$REMOTE_DIR"',
    'pnpm install --frozen-lockfile --prefer-offline',
    'pnpm web:build',
    sidecarCmd,
    'node scripts/run-tauri-build.mjs --bundles app --config \'{"bundle":{"createUpdaterArtifacts":false}}\'',
    'APP_BUNDLE="$(find src-tauri/target -path \'*/release/bundle/macos/*.app\' -maxdepth 5 -type d | head -n 1)"',
    'if [ -z "$APP_BUNDLE" ]; then echo "[push-macos-desktop] Melo.app not found" >&2; exit 1; fi',
    'codesign --verify --deep --strict --verbose=2 "$APP_BUNDLE"',
  ]

  if (sameHost) {
    buildLines.push(
      buildAtomicInstallSnippet({
        sourceExpr: '"$APP_BUNDLE"',
        appDir: options.appDir,
        noRestart: options.noRestart,
      }),
    )
  }

  const transfer = sameHost
    ? null
    : {
        sourceCmd: [
          'set -euo pipefail',
          `REMOTE_DIR=${remoteDirExpr}`,
          'cd "$REMOTE_DIR"',
          'APP_BUNDLE="$(find src-tauri/target -path \'*/release/bundle/macos/*.app\' -maxdepth 5 -type d | head -n 1)"',
          'if [ -z "$APP_BUNDLE" ]; then echo "[push-macos-desktop] Melo.app not found" >&2; exit 1; fi',
          'BUNDLE_DIR="$(dirname "$APP_BUNDLE")"',
          'BUNDLE_NAME="$(basename "$APP_BUNDLE")"',
          'COPYFILE_DISABLE=1 tar -C "$BUNDLE_DIR" -czf - "$BUNDLE_NAME"',
        ].join('\n'),
        targetCmd: [
          'set -euo pipefail',
          'STAGE_DIR="$(mktemp -d)"',
          'trap \'rm -rf "$STAGE_DIR"\' EXIT',
          'tar -C "$STAGE_DIR" -xzf -',
          'EXTRACTED_APP="$(find "$STAGE_DIR" -maxdepth 2 -name \'*.app\' -type d | head -n 1)"',
          'if [ -z "$EXTRACTED_APP" ]; then echo "[push-macos-desktop] extracted .app not found" >&2; exit 1; fi',
          buildAtomicInstallSnippet({
            sourceExpr: '"$EXTRACTED_APP"',
            appDir: options.appDir,
            noRestart: options.noRestart,
          }),
        ].join('\n'),
      }

  return {
    sameHost,
    ensureDirCmd: `mkdir -p ${remoteDirExpr}`,
    rsyncArgs,
    remoteBuildCmd: buildLines.join('\n'),
    transfer,
  }
}

function runChecked(command, args, label) {
  console.log(`[push-macos-desktop] ${label}`)
  const result = spawnSync(command, args, { stdio: 'inherit' })
  if (result.error) {
    throw new Error(`${label} failed to spawn: ${result.error.message}`)
  }
  if (result.status !== 0) {
    throw new Error(`${label} failed with exit code ${result.status}`)
  }
}

/**
 * 通过当前控制机在构建机与目标机之间流式转发压缩包（无需两台 Mac 互信 SSH）。
 *
 * @param {string} buildHost
 * @param {string} targetHost
 * @param {string} sourceCmd
 * @param {string} targetCmd
 * @returns {Promise<void>}
 */
function streamBundleBetweenHosts(buildHost, targetHost, sourceCmd, targetCmd) {
  return new Promise((resolve, reject) => {
    console.log(
      `[push-macos-desktop] streaming Melo.app: ${buildHost} -> ${targetHost}`,
    )
    const src = spawn('ssh', [buildHost, `bash -c ${shellQuote(sourceCmd)}`], {
      stdio: ['ignore', 'pipe', 'inherit'],
    })
    const dst = spawn('ssh', [targetHost, `bash -c ${shellQuote(targetCmd)}`], {
      stdio: ['pipe', 'inherit', 'inherit'],
    })

    let settled = false
    const fail = (err) => {
      if (settled) return
      settled = true
      src.kill()
      dst.kill()
      reject(err)
    }

    src.on('error', (err) =>
      fail(new Error(`ssh ${buildHost} error: ${err.message}`)),
    )
    dst.on('error', (err) =>
      fail(new Error(`ssh ${targetHost} error: ${err.message}`)),
    )
    src.stdout.pipe(dst.stdin)

    let srcCode = null
    let dstCode = null
    const maybeFinish = () => {
      if (srcCode === null || dstCode === null || settled) return
      if (srcCode !== 0) {
        fail(
          new Error(`source tar stream on ${buildHost} exited with ${srcCode}`),
        )
        return
      }
      if (dstCode !== 0) {
        fail(
          new Error(`target install on ${targetHost} exited with ${dstCode}`),
        )
        return
      }
      settled = true
      resolve()
    }

    src.on('close', (code) => {
      srcCode = code ?? 1
      maybeFinish()
    })
    dst.on('close', (code) => {
      dstCode = code ?? 1
      maybeFinish()
    })
  })
}

function printUsage() {
  console.log(`Usage: pnpm desktop:push-mac -- --build-host <ssh-host> [options]

Options:
  --build-host <host>   macOS SSH build host (or env MELO_MAC_BUILD_HOST)
  --target-host <host>  Target macOS SSH host to install Melo.app (defaults to --build-host, or env MELO_MAC_TARGET_HOST)
  --remote-dir <path>   Persistent build cache dir on build host (default: ${DEFAULT_REMOTE_DIR})
  --app-dir <path>      Install directory on target host (default: ${DEFAULT_APP_DIR})
  --profile <name>      Sidecar Cargo profile: release-fast | release (default: ${DEFAULT_SIDECAR_PROFILE})
  --skip-sidecar        Skip rebuilding melo sidecar when only apps/web or src-tauri changed
  --no-restart          Install app without quitting/reopening running Melo.app
  --dry-run             Print execution plan without running SSH/rsync commands
  -h, --help            Show this help message`)
}

async function runCli() {
  const options = parsePushMacArgs(process.argv.slice(2))
  if (options.help) {
    printUsage()
    return
  }

  const scriptDir = path.dirname(fileURLToPath(import.meta.url))
  const repoRoot = path.resolve(scriptDir, '..')
  const plan = buildPushMacPlan(options, repoRoot)

  if (options.dryRun) {
    console.log(
      JSON.stringify(
        {
          mode: plan.sameHost ? 'single-mac' : 'builder-to-target',
          buildHost: options.buildHost,
          targetHost: options.targetHost,
          remoteDir: options.remoteDir,
          appDir: options.appDir,
          profile: options.profile,
          skipSidecar: options.skipSidecar,
          noRestart: options.noRestart,
          rsyncArgs: plan.rsyncArgs,
          remoteBuildCmd: plan.remoteBuildCmd,
          hasRelayTransfer: Boolean(plan.transfer),
        },
        null,
        2,
      ),
    )
    return
  }

  runChecked(
    'ssh',
    [options.buildHost, plan.ensureDirCmd],
    `ensure remote build dir on ${options.buildHost}`,
  )
  runChecked(
    'rsync',
    plan.rsyncArgs,
    `sync workspace to ${options.buildHost}:${options.remoteDir}`,
  )
  runChecked(
    'ssh',
    [options.buildHost, `bash -c ${shellQuote(plan.remoteBuildCmd)}`],
    plan.sameHost
      ? `build, sign, and install Melo.app on ${options.buildHost}`
      : `build and verify Melo.app on ${options.buildHost}`,
  )

  if (plan.transfer) {
    await streamBundleBetweenHosts(
      options.buildHost,
      options.targetHost,
      plan.transfer.sourceCmd,
      plan.transfer.targetCmd,
    )
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli().catch((err) => {
    console.error(
      `[push-macos-desktop] ${err instanceof Error ? err.message : String(err)}`,
    )
    process.exit(1)
  })
}
