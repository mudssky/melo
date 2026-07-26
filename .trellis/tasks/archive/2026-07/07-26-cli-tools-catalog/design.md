# 设计：CLI 工具目录可发现

## 1. 目标与边界

- **做**：机器可读命令目录，供 MCP 注册表与 Agent skill 引用；消灭「只靠 --help 人话」。
- **不做**：反射 clap 全量 schema 生成；实现 MCP；改 domain 播放逻辑。
- **权威**：父任务 `07-26-agent-cli-mcp-roadmap/design.md` 第 5 节字段表 + A0 envelope/exit。

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 元数据源 | 手写/半静态 `ToolSpec` 表 | 一期避免 clap 反射；字段可控（出声语义） |
| 输出 | 走 A0 `emit_success`；`--format json` 默认 Agent 路径 | 与 machine-contract 同构 |
| 入口命令 | `melo tools`（主）+ `melo help --json` 可转发同一表 | 文档与 skill 统一记 `tools` |
| 与 MCP | 共享 `src/cli/tools_catalog.rs` 模块；MCP 读同表或映射 | 禁止两套 name 漂移 |
| 分期覆盖 | 主路径先填齐；A1/A2 新命令由各自任务补条目 | catalog 所有者维护表结构，业务任务补行 |

## 3. 数据 / API 契约

### 3.1 ToolSpec（JSON 字段）

```json
{
  "name": "queue.select",
  "cli": "melo queue select <index>",
  "summary": "Select queue index without starting server audio",
  "args": [
    { "name": "index", "type": "usize", "required": true }
  ],
  "openapi_path": "/api/queue/select",
  "http_method": "POST",
  "needs_daemon": true,
  "mutates_queue": false,
  "starts_server_audio": false,
  "side_effects": ["updates_current_index"],
  "danger_level": "safe",
  "local_only": false
}
```

- `danger_level`：`safe | mutates | maintenance | destructive`
- `db query`：`local_only: true`，`danger_level: maintenance`，无 openapi_path
- `starts_server_audio` / `mutates_queue` 必须与父出声语义表一致

### 3.2 顶层 envelope（成功）

```json
{
  "ok": true,
  "tools": [ /* ToolSpec[] */ ],
  "version": 1
}
```

失败走 A0：`ok:false` + `code`/`message`/`hint`；用法错误 exit **2**。

### 3.3 退出码（继承 A0）

| code | 场景 |
|---|---|
| 0 | 输出成功 |
| 2 | 未知 flag / 互斥参数 |
| 3 | （本命令通常不需 daemon；若强制 probe 失败则 3） |
| 1 | 其它内部错误 |

## 4. 文件归属

| 路径 | 职责 |
|---|---|
| `src/cli/tools_catalog.rs`（新建） | `ToolSpec`、静态表、`list_tools()` |
| `src/cli/args.rs` | `Command::Tools` 块（仅本枚举） |
| `src/cli/run.rs` 或 `dispatch.rs` | 分发到 catalog 打印 |
| `src/cli/mod.rs` | `mod tools_catalog` |
| `src/cli/output.rs`（A0） | 仅调用 emit，不改 helper 语义 |
| `tests/cli_help.rs` / 新建 `tests/cli_tools.rs` | jq 可解析、关键 name 存在、select 字段 |

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 表与 clap 双源漂移 | implement 清单要求 PR 改命令必改 ToolSpec；A1 后 checklist |
| 与 machine-contract 抢 `run.rs` | 末段并行：先合 A0 emit，再合 Tools 臂 |
| MCP 提前 fork 表 | 文档写死：MCP 依赖本模块，禁止复制粘贴 |

## 6. 非目标

- 完整 JSON Schema Draft 全自动
- 覆盖全部冷门 daemon 子命令一期
- i18n summary（一期英文或中英摘要固定即可）

## 7. 验证思路

- 单测：表内 `queue.play` → `starts_server_audio=true`；预留/落地后 `queue.select` → false
- 集成：`melo tools --format json` stdout 可 `jq '.tools | length'`
- 不跑全仓 test 门禁于规划阶段；实现期用 `cargo test -q --test cli_help` / `cli_tools`
