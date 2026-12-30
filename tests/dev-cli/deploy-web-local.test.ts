import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

import { afterEach, describe, expect, it } from 'vitest'
import {
  atomicSyncWebDist,
  parseDeployArgs,
  resolveDeployTargetDir,
} from '../../scripts/deploy-web-local.mjs'

const tempDirs: string[] = []

function makeTempDir(prefix: string): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), prefix))
  tempDirs.push(dir)
  return dir
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop()
    if (dir) {
      fs.rmSync(dir, { recursive: true, force: true })
    }
  }
})

describe('deploy-web-local 原子热推脚本', () => {
  it('按 CLI 参数 > MELO_WEB_DIST_DIR > MELO_DATA_DIR/web-dist 顺序解析目标目录', () => {
    expect(
      resolveDeployTargetDir('/tmp/explicit-dist', {
        MELO_WEB_DIST_DIR: '/tmp/env-dist',
        MELO_DATA_DIR: '/tmp/data',
      }),
    ).toBe(path.resolve('/tmp/explicit-dist'))

    expect(
      resolveDeployTargetDir(null, {
        MELO_WEB_DIST_DIR: '/tmp/env-dist',
        MELO_DATA_DIR: '/tmp/data',
      }),
    ).toBe(path.resolve('/tmp/env-dist'))

    expect(
      resolveDeployTargetDir(null, {
        MELO_DATA_DIR: '/tmp/data',
      }),
    ).toBe(path.resolve('/tmp/data', 'web-dist'))
  })

  it('解析 --skip-build / --target / --verify-url 并拒绝未知参数', () => {
    expect(
      parseDeployArgs([
        '--skip-build',
        '--target',
        '/tmp/web-dist',
        '--verify-url',
        'http://127.0.0.1:38070',
      ]),
    ).toEqual({
      skipBuild: true,
      target: '/tmp/web-dist',
      verifyUrl: 'http://127.0.0.1:38070',
    })

    expect(() => parseDeployArgs(['--unknown'])).toThrow('Unknown argument')
  })

  it('原子替换旧 web-dist 目录、刷新 index.html 时间戳且不遗留临时目录', () => {
    const root = makeTempDir('melo-deploy-web-')
    const sourceV1 = path.join(root, 'src-v1')
    const sourceV2 = path.join(root, 'src-v2')
    const target = path.join(root, 'data', 'web-dist')

    fs.mkdirSync(path.join(sourceV1, 'assets'), { recursive: true })
    fs.writeFileSync(path.join(sourceV1, 'index.html'), '<html>v1</html>')
    fs.writeFileSync(path.join(sourceV1, 'assets', 'old.js'), 'v1')

    const res1 = atomicSyncWebDist(sourceV1, target)
    expect(res1.targetDir).toBe(target)
    expect(res1.indexMtimeMs).toBeGreaterThan(0)
    expect(fs.readFileSync(path.join(target, 'index.html'), 'utf8')).toBe(
      '<html>v1</html>',
    )

    fs.mkdirSync(path.join(sourceV2, 'assets'), { recursive: true })
    fs.writeFileSync(path.join(sourceV2, 'index.html'), '<html>v2</html>')
    fs.writeFileSync(path.join(sourceV2, 'assets', 'new.js'), 'v2')

    const res2 = atomicSyncWebDist(sourceV2, target)
    expect(res2.indexMtimeMs).toBeGreaterThanOrEqual(res1.indexMtimeMs)
    expect(fs.readFileSync(path.join(target, 'index.html'), 'utf8')).toBe(
      '<html>v2</html>',
    )
    expect(fs.existsSync(path.join(target, 'assets', 'new.js'))).toBe(true)
    expect(fs.existsSync(path.join(target, 'assets', 'old.js'))).toBe(false)

    // 父目录中不应遗留 staging/backup 临时目录
    const siblings = fs.readdirSync(path.dirname(target))
    expect(siblings).toEqual(['web-dist'])
  })

  it('源目录缺少 index.html 时直接报错而不破坏现有目标目录', () => {
    const root = makeTempDir('melo-deploy-web-err-')
    const brokenSource = path.join(root, 'broken-dist')
    const target = path.join(root, 'web-dist')
    fs.mkdirSync(brokenSource, { recursive: true })
    fs.mkdirSync(target, { recursive: true })
    fs.writeFileSync(path.join(target, 'index.html'), '<html>keep</html>')

    expect(() => atomicSyncWebDist(brokenSource, target)).toThrow(
      'Missing built frontend entry',
    )
    expect(fs.readFileSync(path.join(target, 'index.html'), 'utf8')).toBe(
      '<html>keep</html>',
    )
  })
})
