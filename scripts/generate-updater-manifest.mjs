#!/usr/bin/env node
/**
 * 扫描 Tauri 桌面端构建产物中的 `.sig` 签名文件，生成 `tauri-plugin-updater` 所需的静态 `latest.json`。
 *
 * 用法：
 * `node scripts/generate-updater-manifest.mjs --version 2.0.0 --artifacts-dir release-artifacts --out dist-release/latest.json [--repo mudssky/melo] [--notes "..."] [--pub-date "2026-12-30T00:00:00Z"]`
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/**
 * 递归收集目录下所有文件路径（按字典序稳定排序）。
 *
 * @param {string} rootDir
 * @returns {string[]}
 */
function walkFiles(rootDir) {
  /** @type {string[]} */
  const results = []
  const stack = [rootDir]

  while (stack.length > 0) {
    const current = stack.pop()
    if (!current || !fs.existsSync(current)) continue
    for (const entry of fs.readdirSync(current, { withFileTypes: true })) {
      const fullPath = path.join(current, entry.name)
      if (entry.isDirectory()) {
        stack.push(fullPath)
      } else if (entry.isFile()) {
        results.push(fullPath)
      }
    }
  }

  return results.sort()
}

/**
 * 从路径片段或文件名推断 Tauri Updater 的 `{os}-{arch}` 基础标识。
 *
 * 优先识别 CI artifact 目录名（如 `desktop-darwin-arm64`、`desktop-windows-amd64`、`desktop-linux-amd64`），
 * 扁平目录场景下再按文件名中的系统/架构关键词兜底。
 *
 * @param {string} relativePath
 * @param {string} assetName
 * @returns {string | null}
 */
function detectBaseTarget(relativePath, assetName) {
  const normalizedPath = relativePath.replaceAll('\\', '/').toLowerCase()
  const lowerName = assetName.toLowerCase()

  if (
    normalizedPath.includes('darwin-arm64') ||
    normalizedPath.includes('aarch64-apple-darwin') ||
    (lowerName.endsWith('.app.tar.gz') &&
      (lowerName.includes('aarch64') || lowerName.includes('arm64')))
  ) {
    return 'darwin-aarch64'
  }
  if (
    normalizedPath.includes('darwin-amd64') ||
    normalizedPath.includes('darwin-x86_64') ||
    normalizedPath.includes('x86_64-apple-darwin')
  ) {
    return 'darwin-x86_64'
  }
  if (
    normalizedPath.includes('windows-amd64') ||
    normalizedPath.includes('windows-x86_64') ||
    lowerName.endsWith('.exe') ||
    lowerName.endsWith('.msi')
  ) {
    if (lowerName.includes('arm64') || lowerName.includes('aarch64')) {
      return 'windows-aarch64'
    }
    return 'windows-x86_64'
  }
  if (
    normalizedPath.includes('linux-arm64') ||
    normalizedPath.includes('linux-aarch64')
  ) {
    return 'linux-aarch64'
  }
  if (
    normalizedPath.includes('linux-amd64') ||
    normalizedPath.includes('linux-x86_64') ||
    lowerName.endsWith('.appimage') ||
    lowerName.endsWith('.deb') ||
    lowerName.endsWith('.rpm')
  ) {
    if (lowerName.includes('arm64') || lowerName.includes('aarch64')) {
      return 'linux-aarch64'
    }
    return 'linux-x86_64'
  }
  if (lowerName.endsWith('.app.tar.gz')) {
    return 'darwin-aarch64'
  }

  return null
}

/**
 * 根据产物路径和文件名，计算应写入 `latest.json` `platforms` 表的目标键列表。
 *
 * `tauri-plugin-updater` 查找顺序为 `[`{os}-{arch}-{installer}`, `{os}-{arch}`]`：
 * - macOS `.app.tar.gz` -> `darwin-aarch64-app` 与兜底 `darwin-aarch64`
 * - Windows NSIS `.exe` -> `windows-x86_64-nsis` 与兜底 `windows-x86_64`
 * - Linux `.AppImage` -> `linux-x86_64-appimage` 与兜底 `linux-x86_64`
 * - Linux `.deb` -> 仅写入 `linux-x86_64-deb`，避免覆盖 AppImage 兜底键
 *
 * @param {string} relativePath
 * @param {string} assetName
 * @returns {string[]}
 */
export function detectUpdaterPlatformKeys(relativePath, assetName) {
  const baseTarget = detectBaseTarget(relativePath, assetName)
  if (!baseTarget) {
    return []
  }

  const lowerName = assetName.toLowerCase()
  if (lowerName.endsWith('.app.tar.gz')) {
    return [`${baseTarget}-app`, baseTarget]
  }
  if (lowerName.endsWith('.exe')) {
    return [`${baseTarget}-nsis`, baseTarget]
  }
  if (lowerName.endsWith('.msi')) {
    return [`${baseTarget}-msi`]
  }
  if (lowerName.endsWith('.appimage')) {
    return [`${baseTarget}-appimage`, baseTarget]
  }
  if (lowerName.endsWith('.deb')) {
    return [`${baseTarget}-deb`]
  }
  if (lowerName.endsWith('.rpm')) {
    return [`${baseTarget}-rpm`]
  }

  return [baseTarget]
}

/**
 * 扫描目录内的 `.sig` 签名与对应安装包，构造 Tauri v2 静态 `latest.json` 对象。
 *
 * @param {{
 *   version: string,
 *   repo?: string,
 *   artifactsDir: string,
 *   notes?: string,
 *   pubDate?: string,
 * }} options
 */
export function buildUpdaterManifest({
  version,
  repo = 'mudssky/melo',
  artifactsDir,
  notes,
  pubDate = new Date().toISOString(),
}) {
  const cleanVersion = version.replace(/^v/i, '')
  const tag = `v${cleanVersion}`
  const baseUrl = `https://github.com/${repo}/releases/download/${tag}`

  const files = walkFiles(artifactsDir)
  const sigFiles = files.filter((filePath) => filePath.endsWith('.sig'))

  /** @type {Record<string, { signature: string, url: string }>} */
  const platforms = {}

  for (const sigPath of sigFiles) {
    const assetPath = sigPath.slice(0, -'.sig'.length)
    if (!fs.existsSync(assetPath)) {
      throw new Error(
        `Missing signed updater asset for signature file: ${sigPath}`,
      )
    }

    const signature = fs.readFileSync(sigPath, 'utf8').trim()
    if (!signature) {
      throw new Error(`Empty signature file: ${sigPath}`)
    }

    const assetName = path.basename(assetPath)
    const relativePath = path.relative(artifactsDir, assetPath)
    const keys = detectUpdaterPlatformKeys(relativePath, assetName)
    if (keys.length === 0) {
      throw new Error(
        `Unable to determine Tauri updater platform key for asset: ${relativePath}`,
      )
    }

    const entry = {
      signature,
      url: `${baseUrl}/${encodeURIComponent(assetName)}`,
    }

    for (const key of keys) {
      platforms[key] = entry
    }
  }

  if (Object.keys(platforms).length === 0) {
    throw new Error(
      `No signed Tauri updater artifacts (*.sig) found under: ${artifactsDir}`,
    )
  }

  /** @type {Record<string, { signature: string, url: string }>} */
  const sortedPlatforms = {}
  for (const key of Object.keys(platforms).sort()) {
    sortedPlatforms[key] = platforms[key]
  }

  return {
    version: cleanVersion,
    notes: notes ?? `Melo ${tag}`,
    pub_date: pubDate,
    platforms: sortedPlatforms,
  }
}

/**
 * 生成并写出 `latest.json` 文件。
 *
 * @param {{
 *   version: string,
 *   repo?: string,
 *   artifactsDir: string,
 *   outFile: string,
 *   notes?: string,
 *   pubDate?: string,
 * }} options
 */
export function writeUpdaterManifest(options) {
  const manifest = buildUpdaterManifest(options)
  fs.mkdirSync(path.dirname(options.outFile), { recursive: true })
  fs.writeFileSync(
    options.outFile,
    `${JSON.stringify(manifest, null, 2)}\n`,
    'utf8',
  )
  return manifest
}

function runCli() {
  const args = process.argv.slice(2)
  const getArg = (flag, fallback = null) => {
    const i = args.indexOf(flag)
    return i >= 0 ? (args[i + 1] ?? fallback) : fallback
  }

  const version = getArg('--version')
  const artifactsDir = getArg('--artifacts-dir')
  const outFile = getArg('--out')
  const repo = getArg('--repo', 'mudssky/melo')
  const notes = getArg('--notes')
  const pubDate = getArg('--pub-date')

  if (!version || !artifactsDir || !outFile) {
    console.error(
      'Usage: node scripts/generate-updater-manifest.mjs --version <semver> --artifacts-dir <dir> --out <latest.json> [--repo owner/repo] [--notes <text>] [--pub-date <rfc3339>]',
    )
    process.exit(1)
  }

  const manifest = writeUpdaterManifest({
    version,
    repo,
    artifactsDir,
    outFile,
    notes: notes ?? undefined,
    pubDate: pubDate ?? undefined,
  })
  console.log(
    `[generate-updater-manifest] wrote ${outFile} (${Object.keys(manifest.platforms).length} platform entries)`,
  )
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli()
}
