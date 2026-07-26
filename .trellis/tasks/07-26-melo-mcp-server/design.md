# 设计：Melo MCP Server

## 1. 目标与边界

- **做**：stdio MCP server，主路径能力 → 带 JSON Schema 的 tools；宿主（Cursor/Claude/…）可 list/call。
- **不做**：一次 mirror 全 OpenAPI；OAuth/远程 MCP；第二套播放状态机；默认暴露破坏性 db 写。
- **硬约束**：MCP **只**经 `ApiClient`/HTTP 达 daemon；出声语义与 CLI **同一表**；工具名与 `tools_catalog` **同构或显式映射表**。

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 入口 | 优先 `melo mcp` 子命令 **或** `src/bin/melo_mcp.rs` 独立 bin | implement 选型；独立 bin 便于宿主配置 `command` |
| 传输 | **stdio** MCP | 本地宿主主流 |
| SDK | 查 crates.io 维护中的 Rust MCP SDK；若过重则薄 JSON-RPC 手写 **仅** tools/list + tools/call | 维护成本优先 |
| 工具集一期 | status、play/pause/next/prev（出声）、queue select/add/show、library search/list/scan、playlist 常用、bootstrap、tasks wait（A2 后）、**不**默认 organize apply | 主路径够用 |
| 错误 | 映射 A0：`ok/code/message/hint/api_code` 进 tool result isError 内容 | 宿主可分支 |
| 发现 daemon | 复用 CLI observe/launch 策略（只连已有 daemon，一期不擅自 start 除非 flag） | 安全 |
| 与 catalog | `ToolSpec.name` → MCP tool name（`.` → `_` 若需） | 防漂移 |

## 3. 架构

```text
MCP host ──stdio──► melo-mcp ──工具注册表（← tools_catalog）──ApiClient──► daemon HTTP
                         │
                         └── 无 domain::player 复制
```

### 3.1 依赖波次

| 波次 | 内容 |
|---|---|
| **A0** | envelope 字段稳定；catalog 可读 |
| **A1** | select/skip/bootstrap/content 可调 |
| **A2** | tasks wait / 可选 watch（watch 长流 MCP 慎用，可二期） |
| **本任务 A3** | 组装 server；主路径 ≥5 tools 可 call |

### 3.2 出声语义（工具必须声明）

与父表一致：`queue_select` / `player_skip_*` → `starts_server_audio=false`；`play`/`next` → true。  
description 字符串写明，避免宿主误调抢扬声器。

### 3.3 危险工具

| tool | 策略 |
|---|---|
| `library_organize_apply` | 一期不注册或名称含 `destructive` 且 description 警告 |
| `db_query` | 可选只读；`danger_level=maintenance`；禁止非 SELECT（与 CLI 一致） |
| `playlist_delete` | 明确命名 + 确认参数 |

## 4. 文件归属

| 路径 | 职责 |
|---|---|
| `src/mcp/` 或 `src/bin/melo_mcp.rs` + `src/mcp/mod.rs` | server 生命周期、stdio、tool 路由 |
| `src/mcp/tools.rs` | 注册表；调用 ApiClient |
| `src/cli/tools_catalog.rs` | **只读复用**（A0）；不在此任务分叉 |
| `src/cli/client.rs` | 复用；缺方法回 A1/A2 补 |
| `README` 片段 / `docs/mcp.md` | 宿主配置示例 |
| `tests/mcp_smoke.rs` 或 `scripts/mcp-smoke.sh` | list + status |
| `Cargo.toml` | bin + 可选 feature `mcp` |

**禁止**：改 Web；在 MCP 内写 SQLite。

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| SDK 烂尾 | 手写最小 JSON-RPC 逃逸舱 |
| 工具爆炸 | 一期 cap 主路径；OpenAPI 全量后置 |
| 与 CLI 语义分叉 | code review：无 player service 直依赖 |
| secret 进日志 | 不 log token；remote 鉴权后置 |

## 6. 非目标

- 云端 MCP gateway
- 资源（resources/prompts）一期全做——可只 tools
- 替代 CLI 人类使用

## 7. 验证思路

- 进程：list_tools 返回 ≥5  
- call `status` 或 `bootstrap` 对真 daemon  
- select 类 description 含不出声
