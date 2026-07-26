# Melo 迭代备忘（Agent / CLI / MCP 控制面）

> 日期：2026-07-26  
> 状态：规划中；与 Web 听感树 **并行、不抢主听路径**。  
> 任务树：`.trellis/tasks/07-26-agent-cli-mcp-roadmap/`

## 现在站在哪

| 层 | 结论 |
|---|---|
| CLI 子命令面 | 主路径齐（play/queue/library/playlist/db/config/daemon + bootstrap/track/tasks/watch） |
| 输出 | A0：`--format json` / envelope；默认 pretty 兼容 |
| 错误 / 退出码 | `ok/code/api_code/message/hint`；exit 0/1/2/3/4 |
| HTTP 契约 | OpenAPI + select/skip/bootstrap/content/tasks.current |
| MCP / Agent skill | `melo-mcp` bin；skill：`.agents/skills/melo-control/` |
| 事件 / 长任务 | `melo tasks wait`；`melo watch` NDJSON |

## 原则

1. **一条协议，三张嘴**：HTTP/OpenAPI 为权威；CLI 与 MCP **只薄封装**，禁止第二套播放语义。
2. **客户端语义不分流**：命令必须写清是否出声、是否改 queue、是否写 session（与 Web 树同一表）。
3. **机器契约优先于人话美化**：Agent 默认 JSON + 稳定 exit；human 为可选。
4. **Agent 先读目录再调命令**：优先 `melo tools --format json`（同源 `src/cli/tools_catalog.rs`，MCP 禁止另起私有表）；控制面操作规程见 **`.agents/skills/melo-control/SKILL.md`**。
5. **可并行于 Web 树**：不阻塞听感 Wave0；共享文件按块所有权拆分。
6. **父任务只做地图与契约**，子任务可开工才 `task.py start`。
7. **`db query` 是旁路**：运维/深查可用；日常曲库读写走 API；**恢复现场用 `melo bootstrap` / `melo track content`，勿用 db query**；**库/歌单变更订阅用 `melo watch` NDJSON，禁止盲 sleep 轮询**（与 frontend 规范一致，旁路写进 skill）。

## 分期（Wave）

| Wave | 主题 | 成功标准 | 子任务 |
|---|---|---|---|
| **A0** | 机器契约 | 任意业务命令可稳定 JSON；错误可解析；exit 可分支 | cli-machine-contract · cli-tools-catalog |
| **A1** | 能力对齐 | select/skip 与 bootstrap/content 可被脚本调用 | cli-playback-semantic-parity · cli-session-content-surface |
| **A2** | 长任务与事件 | 扫库可 wait；库变更可 watch 不盲 sleep | cli-async-tasks-surface · cli-events-watch |
| **A3** | MCP 与 skill | MCP tools 可调主路径；skill 可指导 Agent | melo-mcp-server · melo-agent-skill |

## 推荐开工顺序（含并行）

```text
# 本树内部
A0:  machine-contract  →  tools-catalog
     （tools 可在 contract 的 emit 模块落地后立刻并行写 catalog）

A1:  playback-semantic-parity  ∥  session-content-surface
     （二者都依赖 A0 的输出/错误 helper；互不依赖）

A2:  async-tasks-surface  ∥  events-watch
     （都依赖 A0；与 A1 可在 A0 完成后整体并行）

A3:  melo-mcp-server  →  melo-agent-skill
     （skill 可先起草 CLI 段与 A1 并行；MCP 段等 server 工具表稳定）

# 与 Web 听感树（07-26-iteration-roadmap）并行关系
┌─────────────────────────────┬──────────────────────────────────┐
│ Web 树                      │ Agent 树                         │
├─────────────────────────────┼──────────────────────────────────┤
│ Wave0 hardening / api-ci    │ A0 contract（错峰改 docs.rs）    │
│ Wave0 smoke                 │ A1 命令可进冒烟可选剧本          │
│ Wave1 session / ws / smart  │ A1 session-content / A2 events   │
│ Wave2 lyrics-cover          │ A1 track content 对齐            │
│ Wave3 desktop / plugin      │ A3 MCP（独立）                   │
└─────────────────────────────┴──────────────────────────────────┘

共享文件写守卫（跨树）：
- src/api/docs.rs / server.rs：按路由块；优先合 Web api-contract-ci
- src/domain/player/** 播放语义：Web hardening 为主；Agent 只加 CLI 绑定
- src/cli/**：本树独占
```

### 最大并行度（建议）

| 阶段 | 可同时开工 | 串行依赖 |
|---|---|---|
| 起步 | 1 人：`cli-machine-contract` | 无 |
| A0 后半 | `tools-catalog` + 准备 A1 设计 | 依赖 contract 的 `emit` API |
| A0 完成后 | `playback-semantic-parity` ∥ `session-content-surface` ∥（可选）`async-tasks` 设计 | — |
| A1 中后期 | `async-tasks` ∥ `events-watch` | 依赖 A0 |
| A2 后 | `melo-mcp-server` | 依赖 A0+A1 主命令稳定 |
| 收口 | `melo-agent-skill` | 依赖 MCP 工具名稳定；可提前写 CLI 章 |

## 明确不建实现任务

| 项 | 原因 |
|---|---|
| Agent 直连 SQLite 当主路径 | 破坏 daemon 权威；仅保留 `db query` 旁路 |
| MCP 内再实现播放状态机 | 必须复用 ApiClient/HTTP |
| 完整 beets 查询兼容 | 与 Web 树一致，战略砍掉 |
| 默认 `db reset` | 高风险，永不默认纳入 |
| 把 TUI 画进 CLI 包 | 破坏单独打包边界 |

## 与 Web 备忘关系

- Web：`docs/roadmap-post-web-basic.md` / `07-26-iteration-roadmap`
- 本树：**不重复** Web UI 任务；只补控制面与 Agent 面
- 播放出声语义表以 Web 父任务 `design.md` 为准，本树 CLI 必须对齐

详细契约与文件归属见父任务 `prd.md` / `design.md` / `implement.md`。
