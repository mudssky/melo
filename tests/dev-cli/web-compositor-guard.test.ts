import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { describe, expect, it } from 'vitest'

const WEB_SRC_ROOT = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  '../../apps/web/src',
)

/** 独立 Tauri 无边框迷你小窗不叠加在主 SPA 页面之上，允许保留毛玻璃背景。 */
const BACKDROP_BLUR_ALLOWLIST = new Set(['features/player/MiniPlayer.tsx'])

function walkSourceFiles(dir: string): string[] {
  const out: string[] = []
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const abs = path.join(dir, entry.name)
    if (entry.isDirectory()) {
      out.push(...walkSourceFiles(abs))
      continue
    }
    if (!/\.(tsx?|css)$/.test(entry.name)) continue
    if (/\.test\.(tsx?)$/.test(entry.name)) continue
    out.push(abs)
  }
  return out
}

/** 移除单行与块级注释，避免中文说明中提及禁用属性导致误报。 */
function stripComments(source: string): string {
  return source
    .replace(/\/\*[\s\S]*?\*\//g, '')
    .replace(/(^|[^:])\/\/.*$/gm, '$1')
}

describe('主 SPA 合成层性能守卫（防止 macOS Chrome Metal/Dawn backdrop-filter 回潮）', () => {
  it('主 SPA 抽屉、弹窗、粘性表头与卡片不得重新引入 backdrop-blur / backdropFilter', () => {
    const offenders: string[] = []
    for (const abs of walkSourceFiles(WEB_SRC_ROOT)) {
      const rel = path.relative(WEB_SRC_ROOT, abs).replace(/\\/g, '/')
      if (BACKDROP_BLUR_ALLOWLIST.has(rel)) continue
      const content = stripComments(fs.readFileSync(abs, 'utf8'))
      if (/\bbackdrop-blur(?:-|\b)|\bbackdropFilter\b/.test(content)) {
        offenders.push(rel)
      }
    }
    expect(offenders).toEqual([])
  })
})
