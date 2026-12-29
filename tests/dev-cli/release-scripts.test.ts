import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'
import {
  generatePackageManifests,
  parseSha256Sums,
} from '../../scripts/generate-pkg-manifests.mjs'
import {
  checkVersions,
  normalizeVersion,
  syncVersions,
} from '../../scripts/version-sync.mjs'

const currentDir = path.dirname(fileURLToPath(import.meta.url))
const repoRoot = path.resolve(currentDir, '../..')

describe('release version-sync & package manifest scripts', () => {
  it('verifies all 5 repository manifests share the exact same version', () => {
    const res = checkVersions(repoRoot)
    expect(res.ok).toBe(true)
    expect(res.entries).toHaveLength(5)
    expect(res.version).toBe('2.0.0')
  })

  it('syncs and validates version bump in an isolated temp workspace', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'melo-ver-'))
    try {
      fs.mkdirSync(path.join(tmp, 'src-tauri'), { recursive: true })
      fs.mkdirSync(path.join(tmp, 'apps', 'web'), { recursive: true })
      fs.writeFileSync(
        path.join(tmp, 'Cargo.toml'),
        '[package]\nname = "melo"\nversion = "2.0.0"\n',
      )
      fs.writeFileSync(
        path.join(tmp, 'src-tauri', 'Cargo.toml'),
        '[package]\nname = "melo-desktop"\nversion = "2.0.0"\n',
      )
      fs.writeFileSync(
        path.join(tmp, 'src-tauri', 'tauri.conf.json'),
        '{\n  "version": "2.0.0"\n}\n',
      )
      fs.writeFileSync(
        path.join(tmp, 'package.json'),
        '{\n  "version": "2.0.0"\n}\n',
      )
      fs.writeFileSync(
        path.join(tmp, 'apps', 'web', 'package.json'),
        '{\n  "version": "2.0.0"\n}\n',
      )

      expect(normalizeVersion('v2.1.3')).toBe('2.1.3')
      syncVersions(tmp, 'v2.1.3')
      const checked = checkVersions(tmp, 'v2.1.3')
      expect(checked.ok).toBe(true)
      expect(checked.version).toBe('2.1.3')

      const mismatch = checkVersions(tmp, 'v2.9.0')
      expect(mismatch.ok).toBe(false)
      expect(mismatch.errors).toHaveLength(5)
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true })
    }
  })

  it('generates Homebrew Formula, Cask, and Scoop manifest from SHA256SUMS.txt', () => {
    const sampleSums = [
      `${'a'.repeat(64)}  melo-v2.0.0-darwin-arm64.tar.gz`,
      `${'b'.repeat(64)}  melo-v2.0.0-linux-amd64.tar.gz`,
      `${'c'.repeat(64)}  melo-v2.0.0-linux-arm64.tar.gz`,
      `${'d'.repeat(64)}  melo-v2.0.0-windows-amd64.zip`,
      `${'e'.repeat(64)}  Melo_2.0.0_aarch64.dmg`,
    ].join('\n')

    const parsed = parseSha256Sums(sampleSums)
    expect(parsed['melo-v2.0.0-linux-arm64.tar.gz']).toBe('c'.repeat(64))

    const outDir = fs.mkdtempSync(path.join(os.tmpdir(), 'melo-pkg-'))
    try {
      const written = generatePackageManifests({
        version: 'v2.0.0',
        repo: 'mudssky/melo',
        sums: parsed,
        outDir,
      })
      expect(written).toHaveLength(3)

      const formula = fs.readFileSync(
        path.join(outDir, 'homebrew-tap', 'Formula', 'melo.rb'),
        'utf8',
      )
      expect(formula).toContain('bin.install "melo"')
      expect(formula).toContain('bin.install "melo-mcp"')
      expect(formula).toContain('c'.repeat(64))

      const cask = fs.readFileSync(
        path.join(outDir, 'homebrew-tap', 'Casks', 'melo.rb'),
        'utf8',
      )
      expect(cask).toContain('app "Melo.app"')
      expect(cask).toContain('xattr -cr /Applications/Melo.app')

      const scoop = JSON.parse(
        fs.readFileSync(
          path.join(outDir, 'scoop-bucket', 'bucket', 'melo.json'),
          'utf8',
        ),
      ) as {
        version: string
        bin: string[]
        architecture: { '64bit': { hash: string } }
      }
      expect(scoop.version).toBe('2.0.0')
      expect(scoop.bin).toEqual(['melo.exe', 'melo-mcp.exe'])
      expect(scoop.architecture['64bit'].hash).toBe('d'.repeat(64))
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true })
    }
  })
})
