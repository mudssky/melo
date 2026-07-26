# 对齐前端/桌面 Trellis 规范

## Goal

让 `.trellis/spec/` 反映仓库**当前真实客户端栈**：`apps/web`（React SPA）+ `src-tauri`（Tauri v2 桌面壳）为主线，同时保留 TUI/CLI 作为并列客户端；并修正 backend 目录规范中「单 crate / 无 Web」的过时声明。  
价值：后续 `trellis-implement` / `trellis-check` 与日常 AI 会话不再按「只有 TUI、禁止 React」写代码。

## Background

- `00-bootstrap-guidelines` 曾按当时仓库填充 frontend/backend 规范；当时产品 UI 仅 TUI/CLI。
- 后 MVP 已落地：`pnpm` monorepo（`apps/web`）、顶层 `src-tauri/`、根脚本 `web:*` / `desktop:*`。
- 现有 frontend 规范仍多处写「没有 Web SPA / 不要引入 React」，与代码直接冲突。
- backend `directory-structure.md` 仍写「没有 multi-crate workspace，也没有 React Web 应用」。

## Confirmed Facts

| 事实 | 证据 |
|------|------|
| Web SPA 存在 | `apps/web`、`@melo/web`、React 19 + Vite 7 + RR 7 + React Query + Zustand |
| 桌面壳存在 | `src-tauri/` Tauri v2；`frontendDist` → `apps/web/dist`；sidecar 托管 melo daemon |
| 工作区 | `pnpm-workspace.yaml` packages: `apps/web` |
| Web 分层 | `app/`、`features/*`、`api/`、`stores/`、`components/`、`i18n/`、`styles/` |
| Daemon 仍是真相源 | HTTP `/api/*` + WS；前端 `api/client.ts`、`stores/playbackStore.ts` |
| TUI/CLI 仍在 | `src/tui/`、`src/cli/`，规范中仍有可复用描述 |
| 质量门禁 | 根 `pnpm qa` 含 `typecheck`/`test:ts` 过滤 `@melo/web`；`desktop:check` 等 |

## Requirements

### R1 — Frontend 规范主线切换

1. 重写 `frontend/index.md`：产品客户端面为 **Web SPA + Desktop shell**，TUI/CLI 为并列旧/终端客户端。
2. 删除或改写一切「没有 React / 禁止 React 树 / Web 不存在」类断言。
3. 开发前检查清单优先指向 Web/Desktop 相关指南。

### R2 — 按真实代码重写 frontend 子指南

在**现有文件名**内重写（不另起新 layer 文件名，避免 manifest 断裂）：

| 文件 | 必须覆盖 |
|------|----------|
| `directory-structure.md` | monorepo、`apps/web/src` 树、`src-tauri`、TUI/CLI 位置 |
| `component-guidelines.md` | React 组件 / feature 边界 / CSS Modules；TUI widget 降为附录 |
| `hook-guidelines.md` | 真实 hooks（如 `usePlaybackSync`、`useLocalAudio`、`useHealth`）与 Query 用法 |
| `state-management.md` | daemon 真相源 + Zustand 播放态 + React Query 服务端缓存 + 本地 UI 态 |
| `type-safety.md` | `apps/web` TS 严格配置、`api/types` 与 envelope、Rust DTO 仍权威 |
| `quality-guidelines.md` | Vitest + RTL、`web:test`、Biome、`desktop:check`；TUI 测试保留 |

每篇须：

- 描述**仓库现状**（非理想蓝图）
- 至少 2 个真实路径锚点
- 明确反模式（例如：前端直连 SQLite、绕过 envelope、在组件里散落 fetch）

### R3 — Desktop / Tauri 约定入规范

在 frontend 目录结构或独立小节中写明：

- sidecar 生命周期（启动 / 健康轮询 / shutdown）
- `DEFAULT_MELO_BASE_URL` / `daemon_base_url` 对齐
- `pnpm desktop:prepare|dev|build|check` 与 `src-tauri/README.md` 一致

### R4 — Backend 目录声明修正

更新 `backend/directory-structure.md`（及必要时 `backend/index.md` 一句）：

- melo 主 crate 仍在仓库根 `Cargo.toml`
- 另有 `src-tauri` 独立 Cargo package（桌面壳，非 domain workspace member 亦可如实写）
- 存在 `apps/web` 产品前端；backend 规范不负责 React 细节，只声明边界

### R5 — Bootstrap 任务收尾（本任务末步）

规范刷新并自检通过后：

- 将 `00-bootstrap-guidelines` **finish + archive**（其 checklist 已被本刷新取代）
- 不在本任务内大改 guides 思维指南（除非与事实冲突的一句引用）

## Out of Scope

- 不改产品代码（`apps/web`、`src-tauri`、`src/` 业务逻辑）
- 不新增 UI 框架、不重构 monorepo 结构
- 不重写 `spec/guides/*` 通用思维指南全文
- 不处理 `07-26-web-playback-ux-smooth` 播放 UX（独立任务）
- 不补全签名/公证、多平台打包文档（桌面一期已有 README 即可引用）
- 不强制统一 OpenAPI → 自动生成 TS 客户端（可记为 deferred）

## Acceptance Criteria

- [x] AC1：`frontend/index.md` 明确 Web+Desktop 主线，且不再声称「没有 Web SPA / React 不适用」
- [x] AC2：六个 frontend 子指南均含 Web 真实路径锚点；hook/component 不再禁止 React hooks/组件
- [x] AC3：`state-management.md` 同时描述 daemon 真相源、Zustand、React Query（或等价现用库）
- [x] AC4：Desktop sidecar / 脚本约定可在 frontend 规范中检索到，并与 `src-tauri/README.md` 不矛盾
- [x] AC5：`backend/directory-structure.md` 不再写「无 React / 无第二 crate」类过时断言
- [x] AC6：`rg` 在 `.trellis/spec` 下对「没有 Web SPA」「禁止 React」「Web 不存在」等过时断言无误导命中（允许历史对比句仅出现在明确「已过时」语境则优先直接删除）
- [x] AC7：`00-bootstrap-guidelines` 已 archive（或文档说明阻塞原因）；本任务可 finish/archive

## Key Decisions

| 决策 | 选择 | 理由 |
|------|------|------|
| 规范结构 | **原文件名就地重写** + 主线 Web/Desktop + TUI 附录 | 保持 frontend layer 与现有 agent 加载约定 |
| TUI/CLI | **保留**，降为并列客户端 | 代码仍在，agent 仍会改 TUI |
| 实现方式 | 只改 `.trellis/spec/**` + 任务收尾 | 纯文档对齐，零产品风险 |
| Bootstrap | 本任务末 **archive** | 空脚手架填充任务已被实质刷新取代 |

## Risks / Deferred

| 项 | 说明 |
|----|------|
| 规范与进行中 UX 任务短暂不一致 | `web-playback-ux-smooth` 可能改播放语义；本任务只写**当前**代码事实，UX 合并后再小补 |
| OpenAPI→TS 类型同源 | 现状多为手写 `apps/web/src/api/types.ts`；deferred，不在 MVP |
| backend 是否写成 Cargo workspace | 根仍是单 melo package + 独立 src-tauri；按「两套 Cargo 清单」写，不虚构 workspace |

## Open Questions

（无阻塞项）
