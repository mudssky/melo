import { defineConfig } from 'vitest/config'

/**
 * 根仓 Vitest：仅覆盖 dev-cli 等 Node 侧测试。
 * WebUI 测试由 `pnpm --filter @melo/web test` 执行。
 */
export default defineConfig({
  test: {
    include: ['tests/dev-cli/**/*.test.ts'],
  },
})
