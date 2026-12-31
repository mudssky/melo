#!/usr/bin/env node
/**
 * 根据 GitHub Release 的 `SHA256SUMS.txt` 自动生成多渠道包管理清单：
 * - `homebrew-tap/Formula/melo.rb`（CLI 单二进制 `melo`，含 `melo mcp`，覆盖 macOS arm64 + Linux amd64/arm64）
 * - `homebrew-tap/Casks/melo.rb`（macOS arm64 Tauri 桌面端 `.dmg`）
 * - `scoop-bucket/bucket/melo.json`（Windows amd64 单二进制 `melo.exe`）
 *
 * 通用渲染与校验和解析由 `scripts/pkg-manifests-core`（module-kit/release-scripts）提供。
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import {
  parseSha256Sums,
  renderHomebrewCask as renderCaskCore,
  renderHomebrewFormula as renderFormulaCore,
  renderScoopManifest as renderScoopCore,
} from './pkg-manifests-core/pkg-manifests.mjs'

export { parseSha256Sums }

const CLI_DESCRIPTION =
  'Personal Hi-Fi music daemon, CLI, TUI, Web UI and MCP server'
const DESKTOP_DESCRIPTION =
  'Personal Hi-Fi music player with pure-Rust audio engine and remote daemon support'

/**
 * 渲染 `mudssky/homebrew-tap` 的 Formula `Formula/melo.rb`。
 */
export function renderHomebrewFormula({ version, repo, sums }) {
  const ver = version.replace(/^v/i, '')
  const tag = `v${ver}`
  return renderFormulaCore({
    className: 'Melo',
    binName: 'melo',
    version: ver,
    repo,
    description: CLI_DESCRIPTION,
    assets: {
      darwinArm: `melo-${tag}-darwin-arm64.tar.gz`,
      linuxIntel: `melo-${tag}-linux-amd64.tar.gz`,
      linuxArm: `melo-${tag}-linux-arm64.tar.gz`,
    },
    sums,
  })
}

/**
 * 渲染 `mudssky/homebrew-tap` 的 Cask `Casks/melo.rb`（macOS arm64 桌面端 `.dmg`）。
 */
export function renderHomebrewCask({ version, repo, sums }) {
  const ver = version.replace(/^v/i, '')
  return renderCaskCore({
    token: 'melo',
    name: 'Melo',
    appBundle: 'Melo.app',
    version: ver,
    repo,
    description: DESKTOP_DESCRIPTION,
    dmgName: `Melo_${ver}_aarch64.dmg`,
    sums,
    caveats: [
      'If macOS blocks the unsigned app on first launch, run:',
      '  xattr -rd com.apple.quarantine /Applications/Melo.app',
    ].join('\n'),
  })
}

/**
 * 渲染 `mudssky/scoop-bucket` 的 `bucket/melo.json`（Windows amd64）。
 */
export function renderScoopManifest({ version, repo, sums }) {
  const ver = version.replace(/^v/i, '')
  const tag = `v${ver}`
  return renderScoopCore({
    version: ver,
    repo,
    description: CLI_DESCRIPTION,
    bin: ['melo.exe'],
    assets: {
      win64: `melo-${tag}-windows-amd64.zip`,
    },
    autoupdateTemplates: {
      win64: `https://github.com/${repo}/releases/download/v$version/melo-v$version-windows-amd64.zip`,
    },
    sums,
  })
}

/**
 * 生成并写出 Homebrew Formula、Homebrew Cask（若有 dmg）与 Scoop 清单。
 */
export function generatePackageManifests({
  version,
  repo = 'mudssky/melo',
  sums,
  outDir,
}) {
  const cleanVersion = version.replace(/^v/i, '')
  const written = []

  const formulaPath = path.join(outDir, 'homebrew-tap', 'Formula', 'melo.rb')
  fs.mkdirSync(path.dirname(formulaPath), { recursive: true })
  fs.writeFileSync(
    formulaPath,
    renderHomebrewFormula({ version: cleanVersion, repo, sums }),
    'utf8',
  )
  written.push(formulaPath)

  const dmgName = `Melo_${cleanVersion}_aarch64.dmg`
  if (sums[dmgName]) {
    const caskPath = path.join(outDir, 'homebrew-tap', 'Casks', 'melo.rb')
    fs.mkdirSync(path.dirname(caskPath), { recursive: true })
    fs.writeFileSync(
      caskPath,
      renderHomebrewCask({ version: cleanVersion, repo, sums }),
      'utf8',
    )
    written.push(caskPath)
  }

  const scoopPath = path.join(outDir, 'scoop-bucket', 'bucket', 'melo.json')
  fs.mkdirSync(path.dirname(scoopPath), { recursive: true })
  fs.writeFileSync(
    scoopPath,
    renderScoopManifest({ version: cleanVersion, repo, sums }),
    'utf8',
  )
  written.push(scoopPath)

  return written
}

function runCli() {
  const args = process.argv.slice(2)
  const getArg = (flag, fallback = null) => {
    const i = args.indexOf(flag)
    return i >= 0 ? (args[i + 1] ?? fallback) : fallback
  }

  const version = getArg('--version')
  const sumsFile = getArg('--sums')
  const outDir = getArg('--out-dir')
  const repo = getArg('--repo', 'mudssky/melo')

  if (!version || !sumsFile || !outDir) {
    console.error(
      'Usage: node scripts/generate-pkg-manifests.mjs --version <semver> --sums <SHA256SUMS.txt> --out-dir <dir> [--repo owner/repo]',
    )
    process.exit(1)
  }

  const sums = parseSha256Sums(fs.readFileSync(sumsFile, 'utf8'))
  const written = generatePackageManifests({ version, repo, sums, outDir })
  for (const file of written) {
    console.log(`[generate-pkg-manifests] wrote ${file}`)
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli()
}
