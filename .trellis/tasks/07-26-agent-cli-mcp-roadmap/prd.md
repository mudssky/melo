# Agent / CLI / MCP 控制面路线图

## 状态
**planning** — 与 Web 听感树并行；实现须对各子任务 `task.py start`。

更新：2026-07-26

## 背景
- Web 基本验收已过；`docs/roadmap-post-web-basic.md` **无 CLI/Agent/MCP**。
- CLI 已是一等控制面（`.trellis/spec/frontend`），默认大量 JSON，但：
  - 无统一 `--format` / 结构化错误 / 退出码
  - `queue/select`、`player/skip-*` 仅 HTTP，CLI 未绑
  - 无 tools catalog、无 MCP、无 Agent skill
  - 长任务与事件无机器可读 wait/watch
- 一页备忘：`docs/roadmap-agent-cli-mcp.md`。

## 父任务职责
- 任务地图 / Wave 分期 / **跨任务契约** / **并行顺序**
- **不写业务代码**
- 子任务 start 前须有可执行 design + implement

## 活跃任务地图

### Wave A0 — 机器契约（P0–P1）
| 子任务 | 职责 |
|---|---|
| `07-26-cli-machine-contract` | 全局 format/json、错误 envelope、exit code、收敛输出 helper |
| `07-26-cli-tools-catalog` | `tools`/`help --json`：参数与语义元数据，供 MCP/skill |

### Wave A1 — 能力对齐（P1）
| 子任务 | 职责 |
|---|---|
| `07-26-cli-playback-semantic-parity` | CLI 暴露 select / skip-next / skip-prev（不出声） |
| `07-26-cli-session-content-surface` | bootstrap / track content 等会话与曲目内容 CLI |

### Wave A2 — 长任务与事件（P2）
| 子任务 | 职责 |
|---|---|
| `07-26-cli-async-tasks-surface` | runtime task show / wait |
| `07-26-cli-events-watch` | 事件订阅机器可读流 |

### Wave A3 — MCP 与 skill（P2）
| 子任务 | 职责 |
|---|---|
| `07-26-melo-mcp-server` | stdio MCP，映射 OpenAPI/ApiClient |
| `07-26-melo-agent-skill` | Agent skill 文档与配方 |

## 明确不做（本树不建实现任务）
| 项 | 处理 |
|---|---|
| Agent 主路径直连 SQLite | 禁止；`db query` 旁路保留 |
| MCP 第二套播放语义 | 禁止 |
| Beets 100% 兼容 / 默认 db reset | 与 Web 树一致砍掉 |
| CLI 依赖 TUI | 禁止，保持单独打包 |

## 跨任务契约（摘要）
详见 `design.md`。硬约束：
1. **出声语义表**与 Web 父 design 一致：`skip-*` / `queue/select` 默认**不**启动服务器出声。
2. **输出**：Agent 路径 JSON；成功与失败 envelope 字段稳定。
3. **退出码**：0 成功 / 非 0 可分支（见 design）。
4. **权威**：daemon HTTP；CLI/MCP 不写 SQLite（`db *` 除外且 skill 标明）。
5. **文件归属**：`src/cli/**` 本树；MCP 新入口不污染 Web；共享 API 文件按块拆分。

## 并行与顺序（摘要）
见 `implement.md` 与 `docs/roadmap-agent-cli-mcp.md`。
- 串行骨架：`A0 contract → A1 能力 ∥ A2 长任务 → A3 MCP → skill 收口`
- 与 Web 树：默认可并行；冲突点仅 `docs.rs` / `server.rs` / player 语义（Web hardening 优先）

## 验收（规划层）
- [x] 全部子任务创建并挂父任务
- [x] 每子任务 prd/design/implement 齐全可开工
- [x] 推荐并行顺序写入父 implement 与 docs 备忘
- [x] 一页备忘落地 `docs/roadmap-agent-cli-mcp.md`
- [x] 与 Web 树无重复 UI 实现项
