#!/usr/bin/env node
/**
 * 跨平台执行 `tauri build` 前清理值为空的可选签名/公证环境变量。
 *
 * GitHub Actions 在未配置可选 Secret（如 `APPLE_CERTIFICATE`）时会注入空字符串 `""`，
 * 而 Tauri CLI 会因检测到环境变量存在而尝试调用 `security import -f pkcs12` 导致 macOS 打包失败。
 */

import { spawnSync } from 'node:child_process'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/** 未配置时应彻底删除（而非保留空串）的可选签名环境变量清单。 */
export const OPTIONAL_TAURI_SIGNING_ENV_KEYS = [
  'TAURI_SIGNING_PRIVATE_KEY_PASSWORD',
  'APPLE_CERTIFICATE',
  'APPLE_CERTIFICATE_PASSWORD',
  'APPLE_SIGNING_IDENTITY',
  'APPLE_ID',
  'APPLE_PASSWORD',
  'APPLE_TEAM_ID',
]

/**
 * 过滤掉为空或纯空白的可选签名环境变量，保留非空值及其他无关变量；
 * 在 macOS 上若未配置商业证书与签名身份，则自动回退到 ad-hoc 签名（`APPLE_SIGNING_IDENTITY="-"`），
 * 避免产出的 `.app` / `.dmg` / updater 包仅含 linker 级裸签名而触发 `codesign --verify` 失败。
 *
 * @param {NodeJS.ProcessEnv} rawEnv
 * @param {NodeJS.Platform} [platform=process.platform]
 * @returns {NodeJS.ProcessEnv}
 */
export function sanitizeTauriSigningEnv(rawEnv, platform = process.platform) {
  /** @type {NodeJS.ProcessEnv} */
  const env = { ...rawEnv }
  for (const key of OPTIONAL_TAURI_SIGNING_ENV_KEYS) {
    const val = env[key]
    if (typeof val === 'string' && val.trim().length === 0) {
      delete env[key]
    }
  }
  if (
    platform === 'darwin' &&
    !env.APPLE_CERTIFICATE &&
    !env.APPLE_SIGNING_IDENTITY
  ) {
    env.APPLE_SIGNING_IDENTITY = '-'
  }
  return env
}

function runCli() {
  const tauriArgs = process.argv.slice(2)
  const env = sanitizeTauriSigningEnv(process.env)
  const isWindows = process.platform === 'win32'
  const command = isWindows ? 'pnpm.cmd' : 'pnpm'
  const result = spawnSync(command, ['exec', 'tauri', 'build', ...tauriArgs], {
    stdio: 'inherit',
    env,
    shell: isWindows,
  })
  if (result.error) {
    console.error(
      `[run-tauri-build] failed to spawn tauri: ${result.error.message}`,
    )
    process.exit(1)
  }
  process.exit(result.status ?? 1)
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli()
}
