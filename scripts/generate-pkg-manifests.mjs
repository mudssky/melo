#!/usr/bin/env node
/**
 * 根据 GitHub Release 的 `SHA256SUMS.txt` 自动生成多渠道包管理清单：
 * - `homebrew-tap/Formula/melo.rb`（CLI `melo` + `melo-mcp`，覆盖 macOS arm64 + Linux amd64/arm64）
 * - `homebrew-tap/Casks/melo.rb`（macOS arm64 Tauri 桌面端 `.dmg`）
 * - `scoop-bucket/bucket/melo.json`（Windows amd64 `melo.exe` + `melo-mcp.exe`）
 *
 * 用法：
 * `node scripts/generate-pkg-manifests.mjs --version 2.0.0 --sums SHA256SUMS.txt --out-dir dist-manifests [--repo mudssky/melo]`
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

/**
 * 解析标准 `sha256sum` 输出文本（`<64-hex>  <filename>`）。
 *
 * @param {string} raw
 * @returns {Record<string, string>}
 */
export function parseSha256Sums(raw) {
  /** @type {Record<string, string>} */
  const map = {}
  for (const line of raw.split(/\r?\n/)) {
    const trimmed = line.trim()
    if (!trimmed) continue
    const match = trimmed.match(/^([a-fA-F0-9]{64})\s+\*?(.+)$/)
    if (!match) continue
    const hash = match[1].toLowerCase()
    const file = path.basename(match[2].trim())
    map[file] = hash
  }
  return map
}

function requireSum(sums, filename) {
  const hash = sums[filename]
  if (!hash) {
    throw new Error(`Missing sha256 entry for "${filename}" in SHA256SUMS.txt`)
  }
  return hash
}

/**
 * 渲染 `mudssky/homebrew-tap` 的 Formula `Formula/melo.rb`。
 */
export function renderHomebrewFormula({ version, repo, sums }) {
  const tag = `v${version}`
  const base = `https://github.com/${repo}/releases/download/${tag}`
  const darwinArm = `melo-${tag}-darwin-arm64.tar.gz`
  const linuxAmd = `melo-${tag}-linux-amd64.tar.gz`
  const linuxArm = `melo-${tag}-linux-arm64.tar.gz`

  return `class Melo < Formula
  desc "Personal Hi-Fi music daemon, CLI, TUI, Web UI and MCP server"
  homepage "https://github.com/${repo}"
  version "${version}"
  license "MIT"

  on_macos do
    if Hardware::CPU.arm?
      url "${base}/${darwinArm}"
      sha256 "${requireSum(sums, darwinArm)}"
    end
  end

  on_linux do
    if Hardware::CPU.intel?
      url "${base}/${linuxAmd}"
      sha256 "${requireSum(sums, linuxAmd)}"
    elsif Hardware::CPU.arm?
      url "${base}/${linuxArm}"
      sha256 "${requireSum(sums, linuxArm)}"
    end
  end

  def install
    bin.install "melo"
    bin.install "melo-mcp" if File.exist?("melo-mcp")
  end

  test do
    assert_match "${version}", shell_output("#{bin}/melo --version")
  end
end
`
}

/**
 * 渲染 `mudssky/homebrew-tap` 的 Cask `Casks/melo.rb`（macOS arm64 桌面端 `.dmg`）。
 */
export function renderHomebrewCask({ version, repo, sums }) {
  const tag = `v${version}`
  const dmgName = `Melo_${version}_aarch64.dmg`
  return `cask "melo" do
  arch arm: "aarch64"

  version "${version}"
  sha256 "${requireSum(sums, dmgName)}"

  url "https://github.com/${repo}/releases/download/${tag}/${dmgName}"
  name "Melo"
  desc "Personal Hi-Fi music player with pure-Rust audio engine and remote daemon support"
  homepage "https://github.com/${repo}"

  depends_on arch: :arm64

  app "Melo.app"

  caveats <<~EOS
    If macOS blocks the unsigned app on first launch, run:
      xattr -cr /Applications/Melo.app
  EOS
end
`
}

/**
 * 渲染 `mudssky/scoop-bucket` 的 `bucket/melo.json`（Windows amd64）。
 */
export function renderScoopManifest({ version, repo, sums }) {
  const tag = `v${version}`
  const zipName = `melo-${tag}-windows-amd64.zip`
  const payload = {
    version,
    description: 'Personal Hi-Fi music daemon, CLI, TUI, Web UI and MCP server',
    homepage: `https://github.com/${repo}`,
    license: 'MIT',
    architecture: {
      '64bit': {
        url: `https://github.com/${repo}/releases/download/${tag}/${zipName}`,
        hash: requireSum(sums, zipName),
      },
    },
    bin: ['melo.exe', 'melo-mcp.exe'],
    checkver: 'github',
    autoupdate: {
      architecture: {
        '64bit': {
          url: `https://github.com/${repo}/releases/download/v$version/melo-v$version-windows-amd64.zip`,
        },
      },
      hash: {
        url: '$baseurl/SHA256SUMS.txt',
      },
    },
  }
  return `${JSON.stringify(payload, null, 2)}\n`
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
