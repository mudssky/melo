# Design: 前端/桌面 Trellis 规范刷新

## 边界

| 在范围内 | 不在范围内 |
|----------|------------|
| `.trellis/spec/frontend/*` 全文按现状重写 | `apps/web` / `src-tauri` / melo 业务代码 |
| `.trellis/spec/backend/directory-structure.md`（+ index 必要时一句） | `spec/guides/*` 大改 |
| 任务元数据 / bootstrap 归档 | 新 skill、新 package、生成式 API 客户端 |

## 目标读者与加载方式

- 读者：本仓库 AI agent（`trellis-implement` / `trellis-check` / 会话主 agent）
- 加载：按 frontend / backend layer 的 index + 任务 jsonl 注入
- 因此：**文件名与 layer 目录保持不变**；改的是内容语义

## 信息架构

```text
.trellis/spec/frontend/
├── index.md                 # 多客户端总览：Web/Desktop 主线 + TUI/CLI
├── directory-structure.md   # monorepo + apps/web + src-tauri + tui/cli
├── component-guidelines.md  # React 主 + TUI 附录
├── hook-guidelines.md       # React hooks / Query 主 + TUI helper 附录
├── state-management.md      # daemon 真相 + RQ + Zustand + TUI App
├── type-safety.md           # web TS + Rust DTO + tooling TS
└── quality-guidelines.md    # web 测试门禁 + desktop check + TUI/Rust
```

### 每篇统一骨架（与现有中文规范一致）

1. 标题 + 一句范围摘要  
2. 概述表（技术选择 / 路径）  
3. 模式 / 规则（主线 Web/Desktop）  
4. 附录或并列节：TUI/CLI（若该主题仍相关）  
5. 反模式  
6. 真实锚点（文件路径）

## 内容来源映射

| 规范主题 | 主要源码锚点 |
|----------|--------------|
| 目录 | `apps/web/src/**`、`src-tauri/**`、`pnpm-workspace.yaml`、`src/tui`、`src/cli` |
| 组件 | `AppShell`、`features/*`、`components/*`、`*.module.css`；TUI `src/tui/ui/*` |
| Hooks | `usePlaybackSync`、`useLocalAudio`、`useHealth`、`api/*` |
| 状态 | `stores/playbackStore.ts`、`QueryClient` in `main.tsx`、daemon snapshots |
| 类型 | `apps/web/src/api/types.ts`、`client.ts` envelope、`src/core/model`、`src/api/response.rs` |
| 质量 | `apps/web` vitest + RTL、`package.json` scripts、`pnpm qa` |
| Desktop | `src-tauri/src/lib.rs`、`tauri.conf.json`、`src-tauri/README.md`、`desktop:*` |
| Backend 目录 | 根 `Cargo.toml`、`src-tauri/Cargo.toml`、无虚构 workspace members 列表 |

## 关键不变量（写入规范）

1. **Daemon 是曲库/队列/播放权威**；Web/TUI 只做客户端缓存与命令。  
2. **Web 与 Desktop 共用同一 `apps/web` 产物**；Desktop 额外托管 sidecar。  
3. **API 走 `code/msg/data` envelope**（与 backend error-handling 一致）。  
4. **不在前端打开 SQLite**；不在 Tauri 壳内做一期 HTTP 反向代理（README 已述）。  
5. **TUI 仍合法**；改终端 UI 时读附录，不要误用 React 规范硬套 ratatui。

## Backend 目录修正策略

最小 diff：

- 把「单 crate / 无 React」改为：
  - 产品 daemon/CLI/TUI：**根 package `melo`**
  - 桌面壳：**`src-tauri` 独立 package**
  - 产品 Web：**`apps/web`（pnpm）**；细节见 frontend 规范
- 目录树仍以 `src/` melo 分层为主；文末加「相关顶层目录」表

## 兼容与迁移

- 旧任务 jsonl 若引用 `frontend/*.md` 路径：**无需改路径**
- Agent 行为变化：从「拒绝写 React」→「按 apps/web 约定写」——这是期望结果
- `00-bootstrap-guidelines`：归档后新成员走 join 类任务（若 Trellis 生成），不再引导「从空 TUI 规范 bootstrap」

## 验证策略

- 人工通读 index + 六个子文件 + backend directory  
- `rg` 过时断言扫描  
- 不跑产品测试（无代码变更）；可选 `pnpm qa` 仅当误触了非 spec 文件

## 回滚

- 纯 git revert `.trellis/spec` 与任务归档操作（bootstrap 若已 archive，可用 archive 恢复流程或 git 历史）
