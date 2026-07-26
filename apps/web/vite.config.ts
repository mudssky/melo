import path from 'node:path'
import { fileURLToPath } from 'node:url'

import react from '@vitejs/plugin-react'
import { defineConfig } from 'vitest/config'

const rootDir = path.dirname(fileURLToPath(import.meta.url))

/**
 * Vite 配置：开发代理到本地 daemon，测试使用 jsdom。
 *
 * @returns Vite/Vitest 配置对象
 */
export default defineConfig({
  // 桌面打包走相对资源路径，避免 asset 协议下绝对 / 失效
  base: process.env.TAURI_ENV_PLATFORM ? './' : '/',
  plugins: [react()],
  clearScreen: false,
  envPrefix: ['VITE_', 'TAURI_'],
  resolve: {
    alias: {
      '@': path.resolve(rootDir, 'src'),
    },
  },
  server: {
    // 局域网/主机名访问（如 http://macmini:5174）开发验收
    host: true,
    port: 5174,
    strictPort: false,
    // Vite 7 默认拦非 localhost Host；true = 允许任意 Host（仅开发）
    allowedHosts: true,
    proxy: {
      // 开发态把 /api 转到本机 daemon，避免浏览器 CORS；含 WS 升级
      '/api': {
        target: 'http://127.0.0.1:38123',
        changeOrigin: true,
        ws: true,
      },
    },
  },
  test: {
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    css: true,
    include: ['src/**/*.{test,spec}.{ts,tsx}'],
  },
})
