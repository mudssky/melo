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
  buildUpdaterManifest,
  writeUpdaterManifest,
} from '../../scripts/generate-updater-manifest.mjs'
import {
  buildPushMacPlan,
  parsePushMacArgs,
} from '../../scripts/push-macos-desktop.mjs'
import { sanitizeTauriSigningEnv } from '../../scripts/run-tauri-build.mjs'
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
    expect(res.version).toMatch(/^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/)
    expect(res.entries.every((entry) => entry.version === res.version)).toBe(
      true,
    )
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
      expect(formula).not.toContain('melo-mcp')
      expect(formula).toContain('c'.repeat(64))

      const cask = fs.readFileSync(
        path.join(outDir, 'homebrew-tap', 'Casks', 'melo.rb'),
        'utf8',
      )
      expect(cask).toContain('app "Melo.app"')
      expect(cask).toContain(
        'xattr -rd com.apple.quarantine /Applications/Melo.app',
      )
      expect(cask).not.toContain('xattr -cr')
      expect(cask).not.toContain('--no-quarantine')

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
      expect(scoop.bin).toEqual(['melo.exe'])
      expect(scoop.architecture['64bit'].hash).toBe('d'.repeat(64))
    } finally {
      fs.rmSync(outDir, { recursive: true, force: true })
    }
  })

  it('generates Tauri v2 updater latest.json from signed multi-platform artifacts', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'melo-updater-'))
    try {
      const artifactsDir = path.join(tmp, 'release-artifacts')
      const files: Array<[string, string]> = [
        ['desktop-darwin-arm64/macos/Melo.app.tar.gz', 'tar-bytes'],
        [
          'desktop-darwin-arm64/macos/Melo.app.tar.gz.sig',
          'sig-darwin-arm64\n',
        ],
        ['desktop-windows-amd64/nsis/Melo_2.0.0_x64-setup.exe', 'exe-bytes'],
        [
          'desktop-windows-amd64/nsis/Melo_2.0.0_x64-setup.exe.sig',
          'sig-windows-x64\n',
        ],
        [
          'desktop-linux-amd64/appimage/Melo_2.0.0_amd64.AppImage',
          'appimage-bytes',
        ],
        [
          'desktop-linux-amd64/appimage/Melo_2.0.0_amd64.AppImage.sig',
          'sig-linux-appimage\n',
        ],
        ['desktop-linux-amd64/deb/Melo_2.0.0_amd64.deb', 'deb-bytes'],
        ['desktop-linux-amd64/deb/Melo_2.0.0_amd64.deb.sig', 'sig-linux-deb\n'],
      ]
      for (const [rel, content] of files) {
        const target = path.join(artifactsDir, rel)
        fs.mkdirSync(path.dirname(target), { recursive: true })
        fs.writeFileSync(target, content, 'utf8')
      }

      const outFile = path.join(tmp, 'dist-release', 'latest.json')
      const manifest = writeUpdaterManifest({
        version: 'v2.0.0',
        repo: 'mudssky/melo',
        artifactsDir,
        outFile,
        pubDate: '2026-12-30T00:00:00Z',
      })

      expect(manifest.version).toBe('2.0.0')
      expect(manifest.notes).toBe('Melo v2.0.0')
      expect(manifest.pub_date).toBe('2026-12-30T00:00:00Z')
      expect(manifest.platforms['darwin-aarch64']).toEqual({
        signature: 'sig-darwin-arm64',
        url: 'https://github.com/mudssky/melo/releases/download/v2.0.0/Melo.app.tar.gz',
      })
      expect(manifest.platforms['darwin-aarch64-app']).toEqual(
        manifest.platforms['darwin-aarch64'],
      )
      expect(manifest.platforms['windows-x86_64']).toEqual({
        signature: 'sig-windows-x64',
        url: 'https://github.com/mudssky/melo/releases/download/v2.0.0/Melo_2.0.0_x64-setup.exe',
      })
      expect(manifest.platforms['windows-x86_64-nsis']).toEqual(
        manifest.platforms['windows-x86_64'],
      )
      expect(manifest.platforms['linux-x86_64']).toEqual({
        signature: 'sig-linux-appimage',
        url: 'https://github.com/mudssky/melo/releases/download/v2.0.0/Melo_2.0.0_amd64.AppImage',
      })
      expect(manifest.platforms['linux-x86_64-appimage']).toEqual(
        manifest.platforms['linux-x86_64'],
      )
      expect(manifest.platforms['linux-x86_64-deb']).toEqual({
        signature: 'sig-linux-deb',
        url: 'https://github.com/mudssky/melo/releases/download/v2.0.0/Melo_2.0.0_amd64.deb',
      })

      const written = JSON.parse(fs.readFileSync(outFile, 'utf8'))
      expect(written).toEqual(manifest)
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true })
    }
  })

  it('throws when no signed updater artifacts exist or a signature misses its asset', () => {
    const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'melo-updater-err-'))
    try {
      expect(() =>
        buildUpdaterManifest({
          version: '2.0.0',
          artifactsDir: tmp,
        }),
      ).toThrow(/No signed Tauri updater artifacts/)

      const orphanSig = path.join(
        tmp,
        'desktop-darwin-arm64',
        'Melo.app.tar.gz.sig',
      )
      fs.mkdirSync(path.dirname(orphanSig), { recursive: true })
      fs.writeFileSync(orphanSig, 'sig-only', 'utf8')

      expect(() =>
        buildUpdaterManifest({
          version: '2.0.0',
          artifactsDir: tmp,
        }),
      ).toThrow(/Missing signed updater asset/)
    } finally {
      fs.rmSync(tmp, { recursive: true, force: true })
    }
  })

  it('forbids referencing secrets context directly inside GitHub Actions if conditions', () => {
    const workflowsDir = path.join(repoRoot, '.github', 'workflows')
    const workflowFiles = fs
      .readdirSync(workflowsDir)
      .filter((name) => name.endsWith('.yml') || name.endsWith('.yaml'))
    expect(workflowFiles.length).toBeGreaterThan(0)

    for (const file of workflowFiles) {
      const content = fs.readFileSync(path.join(workflowsDir, file), 'utf8')
      const invalidLines = content
        .split(/\r?\n/)
        .filter((line) => /^\s*if\s*:.*\bsecrets\./.test(line))
      expect(invalidLines, `invalid secrets in if: inside ${file}`).toEqual([])
    }
  })

  it('strips blank optional Apple and updater password env vars before tauri build', () => {
    const sanitized = sanitizeTauriSigningEnv(
      {
        TAURI_SIGNING_PRIVATE_KEY: 'non-empty-key',
        TAURI_SIGNING_PRIVATE_KEY_PASSWORD: '',
        APPLE_CERTIFICATE: '   ',
        APPLE_CERTIFICATE_PASSWORD: '',
        APPLE_SIGNING_IDENTITY: '',
        APPLE_ID: '',
        APPLE_PASSWORD: '',
        APPLE_TEAM_ID: '',
        PATH: '/usr/bin',
      },
      'linux',
    )

    expect(sanitized.TAURI_SIGNING_PRIVATE_KEY).toBe('non-empty-key')
    expect(sanitized.PATH).toBe('/usr/bin')
    expect('TAURI_SIGNING_PRIVATE_KEY_PASSWORD' in sanitized).toBe(false)
    expect('APPLE_CERTIFICATE' in sanitized).toBe(false)
    expect('APPLE_SIGNING_IDENTITY' in sanitized).toBe(false)
    expect('APPLE_TEAM_ID' in sanitized).toBe(false)

    const kept = sanitizeTauriSigningEnv(
      {
        APPLE_CERTIFICATE: 'base64-p12',
        APPLE_TEAM_ID: 'TEAM123',
      },
      'darwin',
    )
    expect(kept.APPLE_CERTIFICATE).toBe('base64-p12')
    expect(kept.APPLE_TEAM_ID).toBe('TEAM123')
    expect('APPLE_SIGNING_IDENTITY' in kept).toBe(false)
  })

  it('falls back to ad-hoc APPLE_SIGNING_IDENTITY on macOS when no commercial cert is configured', () => {
    const darwinAdHoc = sanitizeTauriSigningEnv(
      {
        APPLE_CERTIFICATE: '  ',
        APPLE_SIGNING_IDENTITY: '',
        PATH: '/usr/bin',
      },
      'darwin',
    )
    expect(darwinAdHoc.APPLE_SIGNING_IDENTITY).toBe('-')
    expect('APPLE_CERTIFICATE' in darwinAdHoc).toBe(false)

    const darwinExplicit = sanitizeTauriSigningEnv(
      {
        APPLE_SIGNING_IDENTITY: 'Developer ID Application: Example (TEAMID)',
      },
      'darwin',
    )
    expect(darwinExplicit.APPLE_SIGNING_IDENTITY).toBe(
      'Developer ID Application: Example (TEAMID)',
    )

    const winNoAdHoc = sanitizeTauriSigningEnv({}, 'win32')
    expect('APPLE_SIGNING_IDENTITY' in winNoAdHoc).toBe(false)
  })

  it('verifies macOS app bundle signature and uses quarantine-only xattr tip in release workflow', () => {
    const releaseYml = fs.readFileSync(
      path.join(repoRoot, '.github', 'workflows', 'release.yml'),
      'utf8',
    )
    expect(releaseYml).toContain(
      'codesign --verify --deep --strict --verbose=2',
    )
    expect(releaseYml).toContain(
      'xattr -rd com.apple.quarantine /Applications/Melo.app',
    )
    expect(releaseYml).not.toContain('xattr -cr /Applications/Melo.app')
    expect(releaseYml).not.toContain('--no-quarantine')
  })

  it('packages Windows desktop dual-track artifacts (setup.exe + portable.zip) in release workflow', () => {
    const releaseYml = fs.readFileSync(
      path.join(repoRoot, '.github', 'workflows', 'release.yml'),
      'utf8',
    )
    expect(releaseYml).toContain('--bundles nsis')
    expect(releaseYml).toMatch(/Melo_\$\{version\}_x64-portable\.zip/)
    expect(releaseYml).toContain(
      'src-tauri/target/**/release/bundle/portable/*.zip',
    )
  })

  it('reuses a single melo binary build per platform for both CLI and Tauri Desktop in release workflow', () => {
    const releaseYml = fs.readFileSync(
      path.join(repoRoot, '.github', 'workflows', 'release.yml'),
      'utf8',
    )
    expect(releaseYml).toContain('build-release:')
    expect(releaseYml).not.toMatch(/^\s*build-cli:/m)
    expect(releaseYml).not.toMatch(/^\s*build-desktop:/m)
    expect(releaseYml).toContain(
      'node scripts/prepare-desktop-sidecar.cjs --release --skip-build',
    )
    expect(releaseYml).toMatch(/name: cli-\$\{\{ matrix\.target_label \}\}/)
    expect(releaseYml).toMatch(/name: desktop-\$\{\{ matrix\.target_label \}\}/)
    expect(releaseYml).toContain('needs: [ verify-version, build-release ]')
    const meloBuildOccurrences =
      releaseYml.match(/cargo build --release --bin melo/g) ?? []
    expect(meloBuildOccurrences).toHaveLength(1)
  })

  it('pins all workflow actions to 40-char commit SHAs and keeps rust-cache paths & permissions safe', () => {
    const workflowsDir = path.join(repoRoot, '.github', 'workflows')
    const workflowFiles = fs
      .readdirSync(workflowsDir)
      .filter((name) => name.endsWith('.yml') || name.endsWith('.yaml'))
    expect(workflowFiles.length).toBeGreaterThan(0)

    const pinnedUsesRe =
      /^\s*-?\s*uses:\s+[A-Za-z0-9_.-]+\/[A-Za-z0-9_./-]+@[0-9a-f]{40}\s+#\s+\S+/
    for (const file of workflowFiles) {
      const content = fs.readFileSync(path.join(workflowsDir, file), 'utf8')
      const usesLines = content
        .split(/\r?\n/)
        .filter((line) => /^\s*-?\s*uses:\s+/.test(line))
      expect(usesLines.length, `no uses: lines in ${file}`).toBeGreaterThan(0)
      for (const line of usesLines) {
        expect(line, `unpinned action in ${file}: ${line}`).toMatch(
          pinnedUsesRe,
        )
      }
      // Swatinem/rust-cache workspaces 右侧路径相对左侧 workspace 目录，禁止再拼双层 src-tauri
      expect(
        content,
        `double-nested src-tauri target path in ${file}`,
      ).not.toMatch(/src-tauri\s*->\s*src-tauri\/target/)
    }

    const releaseYml = fs.readFileSync(
      path.join(workflowsDir, 'release.yml'),
      'utf8',
    )
    expect(releaseYml).toMatch(/^permissions:\r?\n {2}contents: read$/m)
    expect(releaseYml).toContain('CARGO_INCREMENTAL: "0"')
    expect(releaseYml).toMatch(
      /shared-key:\s+release-\$\{\{ matrix\.target_label \}\}/,
    )
    expect(releaseYml).toMatch(
      /save-if:\s+\$\{\{ github\.ref == 'refs\/heads\/master' \}\}/,
    )
    expect(releaseYml).toContain('src-tauri -> target')
  })

  it('parses push-macos-desktop CLI flags & env fallbacks and builds safe single/dual-host plans', () => {
    expect(() => parsePushMacArgs([], {})).toThrow(/Missing macOS build host/)
    expect(() =>
      parsePushMacArgs(['--build-host', 'mac-dev', '--profile', 'invalid'], {}),
    ).toThrow(/Invalid --profile/)

    // 单 Mac 自编自装（默认 targetHost = buildHost，使用 release-fast sidecar）
    const singleOpts = parsePushMacArgs(['--', '--build-host', 'my-mac'], {})
    expect(singleOpts.buildHost).toBe('my-mac')
    expect(singleOpts.targetHost).toBe('my-mac')
    expect(singleOpts.profile).toBe('release-fast')
    const singlePlan = buildPushMacPlan(singleOpts, '/workspace/melo')
    expect(singlePlan.sameHost).toBe(true)
    expect(singlePlan.transfer).toBeNull()
    expect(singlePlan.rsyncArgs).toContain('--exclude')
    expect(singlePlan.rsyncArgs).toContain('src-tauri/binaries')
    expect(singlePlan.remoteBuildCmd).toContain(
      "node scripts/prepare-desktop-sidecar.cjs --profile 'release-fast'",
    )
    expect(singlePlan.remoteBuildCmd).toContain(
      'node scripts/run-tauri-build.mjs --bundles app --config \'{"bundle":{"createUpdaterArtifacts":false}}\'',
    )
    expect(singlePlan.remoteBuildCmd).toContain(
      'xattr -rd com.apple.quarantine "$TARGET_APP"',
    )
    expect(singlePlan.remoteBuildCmd).not.toContain('xattr -cr')
    expect(singlePlan.remoteBuildCmd).toContain(
      'codesign --verify --deep --strict "$TARGET_APP"',
    )

    // 双 Mac（构建机 -> 目标机 SSH 管道中转）+ --skip-sidecar + 环境变量
    const dualOpts = parsePushMacArgs(['--skip-sidecar', '--no-restart'], {
      MELO_MAC_BUILD_HOST: 'mac-builder',
      MELO_MAC_TARGET_HOST: 'mac-laptop',
      MELO_MAC_BUILD_DIR: '~/cache/melo',
    })
    expect(dualOpts.buildHost).toBe('mac-builder')
    expect(dualOpts.targetHost).toBe('mac-laptop')
    expect(dualOpts.skipSidecar).toBe(true)
    expect(dualOpts.noRestart).toBe(true)
    const dualPlan = buildPushMacPlan(dualOpts, '/workspace/melo')
    expect(dualPlan.sameHost).toBe(false)
    expect(dualPlan.remoteBuildCmd).toContain(
      'node scripts/prepare-desktop-sidecar.cjs --ensure',
    )
    expect(dualPlan.transfer).not.toBeNull()
    expect(dualPlan.transfer?.sourceCmd).toContain('tar -C "$BUNDLE_DIR"')
    expect(dualPlan.transfer?.targetCmd).toContain(
      'xattr -rd com.apple.quarantine "$TARGET_APP"',
    )
    expect(dualPlan.transfer?.targetCmd).not.toContain('open -a')
  })
})
