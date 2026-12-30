#!/usr/bin/env node
/**
 * 本机自托管 Web 前端秒级原子热推脚本。
 *
 * 流程：
 * 1. 默认先执行 `pnpm web:build`（可用 `--skip-build` 跳过）；
 * 2. 将 `apps/web/dist` 复制到目标目录旁的临时 staging 目录，并刷新 `index.html` 修改时间，
 *    确保时间戳严格新于当前二进制内嵌构建时间；
 * 3. 通过同文件系统 `rename` 原子替换目标 `web-dist` 目录（失败自动回滚），无需重启 `melo.service`；
 * 4. 可选请求 `--verify-url` / `MELO_BASE_URL` 核验线上已返回 `x-melo-web-source: external` 及新 bundle 哈希。
 */

import { execSync } from 'node:child_process'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const DEFAULT_DATA_DIR = '/mnt/data/native_data/melo'

/**
 * 解析命令行参数。
 *
 * @param {string[]} argv
 * @returns {{ skipBuild: boolean; target: string | null; verifyUrl: string | null }}
 */
export function parseDeployArgs(argv) {
  let skipBuild = false
  let target = null
  let verifyUrl = null

  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i]
    if (arg === '--skip-build') {
      skipBuild = true
    } else if (arg === '--target') {
      const next = argv[i + 1]
      if (!next) {
        throw new Error('--target requires a directory path')
      }
      target = next
      i += 1
    } else if (arg === '--verify-url') {
      const next = argv[i + 1]
      if (!next) {
        throw new Error('--verify-url requires a base URL')
      }
      verifyUrl = next
      i += 1
    } else {
      throw new Error(`Unknown argument: ${arg}`)
    }
  }

  return { skipBuild, target, verifyUrl }
}

/**
 * 推导最终的外部前端部署目录。
 *
 * 优先级：`--target` > `MELO_WEB_DIST_DIR` > `${MELO_DATA_DIR || /mnt/data/native_data/melo}/web-dist`。
 *
 * @param {string | null} cliTarget
 * @param {Record<string, string | undefined>} env
 * @returns {string}
 */
export function resolveDeployTargetDir(cliTarget, env = process.env) {
  const explicit = cliTarget?.trim() || env.MELO_WEB_DIST_DIR?.trim()
  if (explicit) {
    return path.resolve(explicit)
  }
  const dataDir = env.MELO_DATA_DIR?.trim() || DEFAULT_DATA_DIR
  return path.resolve(dataDir, 'web-dist')
}

/**
 * 将构建产物目录原子同步到目标 `web-dist` 目录。
 *
 * 通过同父目录 staging + rename 交换避免并发请求读到半截产物；
 * 替换失败时自动将旧备份移回原位。
 *
 * @param {string} sourceDir
 * @param {string} targetDir
 * @returns {{ targetDir: string; indexMtimeMs: number }}
 */
export function atomicSyncWebDist(sourceDir, targetDir) {
  const resolvedSource = path.resolve(sourceDir)
  const sourceIndex = path.join(resolvedSource, 'index.html')
  if (!fs.existsSync(sourceIndex)) {
    throw new Error(`Missing built frontend entry: ${sourceIndex}`)
  }

  const resolvedTarget = path.resolve(targetDir)
  const parentDir = path.dirname(resolvedTarget)
  const baseName = path.basename(resolvedTarget)
  fs.mkdirSync(parentDir, { recursive: true })

  const stamp = `${process.pid}-${Date.now()}`
  const stagingDir = path.join(parentDir, `.${baseName}.staging-${stamp}`)
  const backupDir = path.join(parentDir, `.${baseName}.backup-${stamp}`)

  fs.cpSync(resolvedSource, stagingDir, { recursive: true })
  const stagingIndex = path.join(stagingDir, 'index.html')
  const now = new Date()
  fs.utimesSync(stagingIndex, now, now)
  const indexMtimeMs = Math.floor(fs.statSync(stagingIndex).mtimeMs)

  const hadExisting = fs.existsSync(resolvedTarget)
  try {
    if (hadExisting) {
      fs.renameSync(resolvedTarget, backupDir)
    }
    fs.renameSync(stagingDir, resolvedTarget)
  } catch (err) {
    if (
      hadExisting &&
      !fs.existsSync(resolvedTarget) &&
      fs.existsSync(backupDir)
    ) {
      fs.renameSync(backupDir, resolvedTarget)
    }
    fs.rmSync(stagingDir, { recursive: true, force: true })
    throw err
  }

  if (hadExisting) {
    fs.rmSync(backupDir, { recursive: true, force: true })
  }

  return { targetDir: resolvedTarget, indexMtimeMs }
}

/**
 * 校验运行中的 Melo 服务是否已切到最新外置前端。
 *
 * @param {string} baseUrl
 * @returns {Promise<{ source: string | null; bundle: string | null }>}
 */
async function verifyLiveServer(baseUrl) {
  const url = `${baseUrl.replace(/\/+$/, '')}/`
  const resp = await fetch(url)
  if (!resp.ok) {
    throw new Error(`Verify request failed: ${resp.status} ${resp.statusText}`)
  }
  const source = resp.headers.get('x-melo-web-source')
  const html = await resp.text()
  const match = html.match(/index-[^"']+\.js/)
  return { source, bundle: match?.[0] ?? null }
}

async function runCli() {
  const scriptDir = path.dirname(fileURLToPath(import.meta.url))
  const rootDir = path.resolve(scriptDir, '..')
  const args = parseDeployArgs(process.argv.slice(2))

  if (!args.skipBuild) {
    execSync('pnpm web:build', { cwd: rootDir, stdio: 'inherit' })
  }

  const sourceDir = path.join(rootDir, 'apps', 'web', 'dist')
  const targetDir = resolveDeployTargetDir(args.target, process.env)
  const { indexMtimeMs } = atomicSyncWebDist(sourceDir, targetDir)
  console.log(
    `[deploy-web] Atomically synced ${sourceDir} -> ${targetDir} (index.html mtime=${indexMtimeMs})`,
  )

  const verifyUrl = args.verifyUrl ?? process.env.MELO_BASE_URL?.trim() ?? null
  if (verifyUrl) {
    try {
      const { source, bundle } = await verifyLiveServer(verifyUrl)
      console.log(
        `[deploy-web] Live check (${verifyUrl}): x-melo-web-source=${source ?? 'unknown'}, bundle=${bundle ?? 'unknown'}`,
      )
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err)
      console.warn(
        `[deploy-web] Live check skipped/failed (${verifyUrl}): ${msg}`,
      )
    }
  }
}

const isEntrypoint =
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)

if (isEntrypoint) {
  runCli().catch((err) => {
    console.error(err instanceof Error ? err.message : String(err))
    process.exit(1)
  })
}
