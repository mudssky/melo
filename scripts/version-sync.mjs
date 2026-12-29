#!/usr/bin/env node
/**
 * Melo 仓内统一版本号校验与一键同步脚本。
 *
 * 维护 5 处清单版本一致：
 * - `Cargo.toml`
 * - `src-tauri/Cargo.toml`
 * - `src-tauri/tauri.conf.json`
 * - `package.json`
 * - `apps/web/package.json`
 *
 * 用法：
 * - `node scripts/version-sync.mjs --check [--tag v2.0.0]`
 * - `node scripts/version-sync.mjs --set 2.0.1`
 */

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const SEMVER_RE = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/

export const MANIFEST_FILES = [
  { rel: 'Cargo.toml', kind: 'cargo' },
  { rel: 'src-tauri/Cargo.toml', kind: 'cargo' },
  { rel: 'src-tauri/tauri.conf.json', kind: 'json' },
  { rel: 'package.json', kind: 'json' },
  { rel: 'apps/web/package.json', kind: 'json' },
]

/**
 * 规范化语义化版本号（自动去掉前导 `v`）。
 *
 * @param {string} raw
 * @returns {string}
 */
export function normalizeVersion(raw) {
  const cleaned = String(raw ?? '')
    .trim()
    .replace(/^v/i, '')
  if (!SEMVER_RE.test(cleaned)) {
    throw new Error(`Invalid semantic version: "${raw}"`)
  }
  return cleaned
}

/**
 * 读取指定项目根目录下所有 5 个清单的当前版本号。
 *
 * @param {string} rootDir
 * @returns {Array<{ rel: string; version: string }>}
 */
export function readManifestVersions(rootDir) {
  return MANIFEST_FILES.map(({ rel, kind }) => {
    const abs = path.join(rootDir, rel)
    const content = fs.readFileSync(abs, 'utf8')
    if (kind === 'json') {
      const parsed = JSON.parse(content)
      if (typeof parsed.version !== 'string') {
        throw new Error(`Missing "version" field in ${rel}`)
      }
      return { rel, version: parsed.version }
    }
    const match = content.match(/^\[package\][\s\S]*?^version\s*=\s*"([^"]+)"/m)
    if (!match?.[1]) {
      throw new Error(`Missing [package].version in ${rel}`)
    }
    return { rel, version: match[1] }
  })
}

/**
 * 校验仓内所有清单版本号是否完全一致，并可选与 Git Tag 对齐。
 *
 * @param {string} rootDir
 * @param {string | null} [expectedTag]
 * @returns {{ ok: boolean; version: string | null; entries: Array<{ rel: string; version: string }>; errors: string[] }}
 */
export function checkVersions(rootDir, expectedTag = null) {
  const entries = readManifestVersions(rootDir)
  const errors = []
  const expected = expectedTag
    ? normalizeVersion(expectedTag)
    : (entries[0]?.version ?? null)

  for (const entry of entries) {
    if (entry.version !== expected) {
      errors.push(
        `${entry.rel}: found "${entry.version}", expected "${expected}"`,
      )
    }
  }
  return {
    ok: errors.length === 0,
    version: expected,
    entries,
    errors,
  }
}

/**
 * 将所有 5 个清单的版本号统一更新为目标版本。
 *
 * @param {string} rootDir
 * @param {string} nextRawVersion
 * @returns {string}
 */
export function syncVersions(rootDir, nextRawVersion) {
  const nextVersion = normalizeVersion(nextRawVersion)
  for (const { rel, kind } of MANIFEST_FILES) {
    const abs = path.join(rootDir, rel)
    const content = fs.readFileSync(abs, 'utf8')
    if (kind === 'json') {
      const updated = content.replace(
        /("version"\s*:\s*)"[^"]+"/,
        `$1"${nextVersion}"`,
      )
      fs.writeFileSync(abs, updated, 'utf8')
    } else {
      const updated = content.replace(
        /(^\[package\][\s\S]*?^version\s*=\s*)"[^"]+"/m,
        `$1"${nextVersion}"`,
      )
      fs.writeFileSync(abs, updated, 'utf8')
    }
  }
  return nextVersion
}

function runCli() {
  const scriptDir = path.dirname(fileURLToPath(import.meta.url))
  const rootDir = path.resolve(scriptDir, '..')
  const argv = process.argv.slice(2)

  if (argv.includes('--check')) {
    const tagIdx = argv.indexOf('--tag')
    const tag = tagIdx >= 0 ? (argv[tagIdx + 1] ?? null) : null
    const res = checkVersions(rootDir, tag)
    if (!res.ok) {
      console.error('[version-sync] Version mismatch detected:')
      for (const err of res.errors) {
        console.error(`  - ${err}`)
      }
      process.exit(1)
    }
    console.log(
      `[version-sync] OK: all ${res.entries.length} manifests match v${res.version}`,
    )
    return
  }

  const setIdx = argv.indexOf('--set')
  if (setIdx >= 0) {
    const target = argv[setIdx + 1]
    if (!target) {
      console.error('Usage: node scripts/version-sync.mjs --set <semver>')
      process.exit(1)
    }
    const version = syncVersions(rootDir, target)
    console.log(`[version-sync] Updated all manifests to ${version}`)
    return
  }

  console.error(
    'Usage: node scripts/version-sync.mjs --check [--tag vX.Y.Z] | --set <semver>',
  )
  process.exit(1)
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  runCli()
}
