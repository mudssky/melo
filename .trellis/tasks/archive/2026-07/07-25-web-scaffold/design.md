# WebUI 脚手架 — 设计（可开工）

## 体验 SoT
父级 `07-25-web-frontend/design-system.md`。

## 决策（已拍板）
- 包路径：`apps/web/`（顶层，与 `src/` 同级）
- 构建：Vite + React 19 + TypeScript
- 路由：react-router v7（数据模式可选，BrowserRouter（Tauri v2 用 tauri://localhost；Web 用 http））
- 状态：TanStack Query（REST）；播放态用轻量 store（自建 Context 或 Zustand，**先 Zustand**）
- 样式：**CSS Variables + CSS Modules**（不引入 Tailwind，保持与 TUI 简洁一致的节奏；如后续需要再评估）
- 图标：`lucide-react`
- 测试：Vitest + @testing-library/react
- 质量：Biome（已仓库级）+ tsc

## 必须落地
1. `apps/web/package.json`、`apps/web/vite.config.ts`、`apps/web/tsconfig.json`
2. `apps/web/src/styles/tokens.css`：**逐字复制** design-system §5 的 CSS 变量
3. `apps/web/src/app/AppShell.tsx`：TopBar / Sidebar / Main 占位，预留 PlayerBar 高度 80px
4. `apps/web/src/app/routes.tsx`：空路由 `/library /playlists /settings`
5. `apps/web/src/api/client.ts`：baseURL 读 `import.meta.env.VITE_MELO_BASE_URL`（默认 `http://127.0.0.1:38123`），统一解包 `ApiResponse<T>`
6. `apps/web/src/api/types.ts`：从 `docs/openapi/melo.openapi.json` 至少手抄 health/status/queue/player 的响应类型
7. `vite.config.ts` `server.proxy['/api']` → daemon，避免 CORS 调试
8. 根 `package.json` workspace 接入（pnpm-workspace.yaml 增加 `apps/web`）
9. `pnpm qa:ts` 在 web 包可跑（空测试也算）
10. README 一节：`pnpm --filter @melo/web dev` 或 `pnpm --filter apps/web dev`

## 边界
- 不做任何业务页面（占位组件即可）
- 不做播放器逻辑（只占位高度）
- 不接鉴权

## 风险
- monorepo workspace 与 lint-staged 范围要更新
- Vite 与 ESM/CJS 依赖兼容（lucide-react 是 ESM）


## 与 Tauri 的关系（B 方案：Sidecar）
- 前端构建产物 `apps/web/dist/` 会被 Tauri 壳加载（见 `07-25-desktop-tauri-shell`）
- 因此 **不使用** hash router 不利于 file:// 的限制 — 但 Tauri v2 默认用 `tauri://localhost`，BrowserRouter 可用
- vite base path 保持默认 `/`；Tauri 通过 `frontendDist` 指向 dist
- 不要硬编码 `http://` URL 在前端静态资源里（用环境变量或 runtime 配置）


## 文件归属（own_files）
- **可改**：`apps/web/**`、`pnpm-workspace.yaml`、根 `package.json`（仅 workspace 相关 scripts）、`biome.json`/`lint-staged.config.mjs`（仅 web 范围）、`README.md`（web 一节）
- **禁止**：`src/**`、`src-tauri/**`、其他 Trellis 任务文档
