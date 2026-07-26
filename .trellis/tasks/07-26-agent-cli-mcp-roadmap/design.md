# 设计：Agent/CLI/MCP 跨任务契约

## 1. 目标
在并行开发下锁定 **输出、错误、出声语义、协议单一性**，避免 CLI / MCP / Web 三套播放语义。

## 2. 协议分层

```text
Agent ──► MCP tools ──┐
脚本 ──► melo CLI ────┼──► ApiClient / HTTP ──► daemon
人 ────► melo CLI ────┘         ▲
                                └── OpenAPI 为 schema 真源
```

- MCP **不得**内嵌 domain 播放逻辑。
- CLI 与 MCP 共享同一语义表与同一 DTO。

## 3. 播放出声语义表（对齐 Web 树）

| API / CLI 动作 | 改 queue | 改 current | 启动服务器出声 |
|---|---|---|---|
| `play` / `queue play` / `next`/`prev` | 视命令 | 是 | **是** |
| `queue select` / `player skip-next|skip-prev` | 否/索引 | 是 | **否** |
| volume/mode/seek | 否 | 否 | 否 |

CLI 新增命令必须在子任务 PRD 填齐四列。

## 4. 机器输出契约

### 4.1 成功
- 默认（Agent/推荐）：**compact JSON** 写 stdout（pretty 可用 `--format pretty-json` 或兼容现有 pretty）。
- 全局：`--format json|pretty|human` 或等价 `--json`；**业务命令不得 silent 人话混 JSON**。

### 4.2 失败 envelope（stdout 或 stderr 二选一，全树统一）
```json
{
  "ok": false,
  "code": "daemon_unavailable | api_error | usage | internal",
  "api_code": 0,
  "message": "…",
  "hint": "…"
}
```
- `api_error` 时保留 HTTP/业务 `api_code`。
- 与 `ApiResponse` 数字 code 可映射，不吞掉。

### 4.3 退出码
| code | 含义 |
|---|---|
| 0 | 成功 |
| 2 | 用法/参数 |
| 3 | daemon 不可用 |
| 4 | 传输/协议解析失败 |
| 1 | 其它业务失败（含 api_error） |

实现落在 `cli-machine-contract` 的统一 `emit`/`exit` helper。

## 5. Tools catalog
- `melo tools --json`（或 `help --json`）：每条含 `name`、`args`、`openapi_path`、`mutates_queue`、`starts_server_audio`、`needs_daemon`、`side_effects`。
- MCP 工具名与 catalog `name` **同构或可映射表**，禁止漂移。

## 6. 长任务与事件
- Task：优先复用现有 runtime task 模型 / API；CLI `tasks show|wait`。
- Events：订阅现有 WS/EventBus；输出 NDJSON 一行一事件；可过滤 kind。
- 禁止 skill 教 Agent `sleep 5` 当唯一等待策略。

## 7. `db query` 边界
- 只读 SELECT；维护/诊断/复杂报表。
- **不**替代 `library search` / playlist API。
- skill 与 catalog 标记 `danger_level: maintenance`。

## 8. 与 Web 树共享风险
| 风险 | 缓解 |
|---|---|
| 双改 `docs.rs` | Web api-contract-ci 优先；Agent 任务只登记本任务 path |
| 播放语义回退 | 以 Web design 表为准；CLI 只绑不改 domain 默认 |
| 输出破坏现有脚本 | machine-contract 保留 pretty 兼容；测 cli_remote |
| MCP 范围膨胀 | A3 只覆盖主路径工具，不 mirror 全 OpenAPI 一次 |

## 9. 非目标
- 多租户 Agent 鉴权产品化
- 云端 MCP
- 重写 clap 到另一框架
