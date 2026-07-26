# 实施地图：Agent/CLI/MCP 控制面

## 推荐开发顺序（并行友好）

```text
1. [串行] A0: cli-machine-contract
2. [接续] A0: cli-tools-catalog        # 依赖 emit 与字段稳定；可与 contract 末段重叠
3. [并行] A1: playback-semantic-parity ∥ session-content-surface
4. [并行] A2: async-tasks-surface ∥ events-watch
   # 4 可与 3 在 A0 完成后同时开（文件冲突低）
5. [串行] A3: melo-mcp-server
6. [串行/收口] A3: melo-agent-skill    # CLI 章可在 3 后预写；MCP 章等 5
```

### 与 Web 树并行建议
| 你在做 Web… | 可同时做 Agent… |
|---|---|
| playback-hardening / api-contract-ci | **machine-contract**（错峰 `docs.rs`） |
| session-bootstrap / lyrics-cover | session-content-surface / track content |
| ws-client-library-refresh | events-watch（后端事件已有则前端/CLI 各吃） |
| desktop / plugin | mcp-server（独立） |

## 文件所有权（默认）

| 区域 | 主责任务 |
|---|---|
| `src/cli/` 输出 helper、exit、global flags | cli-machine-contract |
| `src/cli/args.rs` tools/help 元数据命令 | cli-tools-catalog（+ 各任务只改本枚举块） |
| `src/cli/run.rs` 播放/队列绑定 | playback-semantic-parity |
| bootstrap / track content CLI | session-content-surface |
| tasks CLI + ApiClient task 方法 | async-tasks-surface |
| watch / WS CLI 客户端 | events-watch |
| MCP 入口（`src/bin` 或 `src/mcp`） | melo-mcp-server |
| skill 文档（`.agents/skills` 或约定目录） | melo-agent-skill |
| `src/cli/client.rs` 新 HTTP 方法 | 谁暴露谁加；decode 统一归 contract |
| `src/api/docs.rs` / `server.rs` | 仅登记本任务路由；Web 契约任务优先合并 |

### 共享写守卫
- `args.rs`：只改本任务 Command 块
- `client.rs`：只加方法，不改无关签名
- `run.rs`：match 臂按命令块
- 冲突：先合 A0 contract，再合业务命令

## 父任务完成定义
- 子任务按 Wave 归档；父任务在 **A0+A1 主路径完成** 或达令宣布阶段结束后 finish/archive
- 父任务本身无业务代码 commit 要求（可随 docs 备忘提交）

## 验证总闸
- 各子任务自带验收（`tests/cli_*.rs`、MCP smoke）
- 涉及 API：`pnpm docs:api:check`
- 合并前：`pnpm qa`
