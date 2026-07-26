---
name: melo-control
description: "控制 Melo 播放器 daemon：发现服务、读 tools 目录、机器可读 JSON、出声语义、queue select/skip、扫库 wait/watch、CLI 与 MCP 选用。Use when Agent 要播控、点歌、扫库、查队列/状态、挂 melo-mcp，或用户提到 melo CLI / MCP / 不出声切歌。"
---

# Melo 控制面（CLI + MCP）

教 Agent **如何正确操控 Melo daemon**，不实现业务，不另造 API。

权威来源（冲突时以代码/文档为准，勿死记本 skill）：

- 路线图：`docs/roadmap-agent-cli-mcp.md`
- MCP 宿主配置：`docs/mcp.md`
- 工具表源码：`src/cli/tools_catalog.rs`（运行时：`melo tools --format json`）
- OpenAPI：`melo daemon docs` / daemon 的 `/api/openapi.json`
- 出声语义详表：`references/playback-semantics.md`
- 可复制配方：`references/recipes.md`

## 何时用 / 非目标

**用本 skill 当：**

- 要 play/pause/next、队列、搜库、扫库、bootstrap 恢复现场
- 要 **不出声** 只改 current（`queue select` / `player skip-*`）
- 要挂 Cursor/Claude 等宿主的 `melo-mcp`
- 要在长任务后 `tasks wait` 或 `watch` 订阅库变更

**不要用本 skill 当：**

- Web/TUI 听感 UI、封面动画、歌词滚动实现
- 主路径直连 SQLite 读写曲库（旁路见下文）
- 把本文件当 OpenAPI 全文替代品

## 1. 发现 daemon

优先保证 daemon 已起，再调业务命令：

```bash
melo daemon status --json
# 不可用时
melo daemon start
melo daemon status --json
```

环境变量（测试/远程常用）：

- `MELO_BASE_URL`：例如 `http://127.0.0.1:<port>`
- `MELO_API_TOKEN`：鉴权开启时的 Bearer（**禁止**写进 skill 示例的真实 secret）

MCP **不会**擅自 `daemon start`；宿主侧需先起 daemon 或由人/脚本启动。

## 2. 机器契约（A0）

### 输出

- Agent/脚本：**始终**加全局 `--format json` 或前导 `--json`
- 默认 pretty JSON 兼容人类；不要假设 pretty 可稳定 jq 多行

```bash
melo --format json status
melo --json bootstrap
melo tools --format json
```

### 失败 envelope（stderr JSON）

| 字段 | 含义 |
|---|---|
| `ok` | 恒 `false` |
| `code` | `daemon_unavailable` / `api_error` / `usage` / `transport` / `internal` |
| `api_code` | 业务数字码；非 api_error 时多为 `0` |
| `message` | 主消息 |
| `hint` | 下一步提示（可空串） |

### 退出码

| exit | 含义 |
|---|---|
| `0` | 成功 |
| `1` | `api_error` 或 `internal`（含业务失败、部分 timeout） |
| `2` | `usage`（参数/非法 kind 等） |
| `3` | `daemon_unavailable`（连不上 daemon / watch 中断等） |
| `4` | `transport` |

**分支建议：** exit 3 → 起 daemon 或检查 `MELO_BASE_URL`；exit 2 → 修参数；exit 1 → 读 `api_code`/`message`。

### 流式例外

`melo watch` 成功路径是 **stdout NDJSON 一行一事件**，不是整页 success 数组；连接失败仍走 A0 envelope + exit 3。

## 3. 先读 tools，再发明命令

```bash
melo tools --format json | jq '.tools[] | {name, cli, starts_server_audio, needs_daemon, danger_level}'
```

规则：

1. **禁止**私建 MCP 工具表；MCP 名与 catalog **同构**（点分路径，如 `queue.select`）
2. 调用前确认 `starts_server_audio`、`mutates_queue`、`danger_level`
3. 不确定的命令：先 `melo <cmd> --help`，再 `tools` 查 openapi_path

## 4. 出声语义（必读）

完整表见 `references/playback-semantics.md`。硬规则摘要：

| 意图 | 该用 | 禁止当成 |
|---|---|---|
| 只改当前索引、**不出声** | `melo queue select <index>` / `melo player skip-next` / `skip-prev` | `melo next` / `melo prev` |
| 明确要出声切歌/播放 | `melo play` / `melo next` / `melo prev` / `melo queue play …` | 把 select 当 play |
| 恢复现场只读 | `melo bootstrap` | `melo db query` 拼现场 |
| 歌词/封面元数据 | `melo track content --song-id <id>` | 扫全库 SQL |

`starts_server_audio=true` 会动 daemon 播放器发声；Agent 默认 **保守**：能 silent 就 silent。

## 5. 会话与内容

```bash
# 客户端启动包：runtime + default_playback_mode 等
melo bootstrap --format json

# 单曲内容（歌词时间轴、封面摘要）
melo track content --song-id 1 --format json
```

与 `melo status` 区别：`status` ≈ player 快照；`bootstrap` ≈ 打开客户端用的低频启动包。两者都 **不出声、不改 queue**。

## 6. 长任务与事件（禁止盲 sleep）

### 异步任务（单槽 RuntimeTask）

```bash
melo library scan /path/to/Music
melo tasks show --format json
melo tasks wait --timeout-ms 120000 --interval-ms 300 --format json
# 可选：--task-id <id>
```

- 默认：**已空闲**（current=null）→ wait **立即成功** `reason=idle`（scan 已结束也不卡死）
- 失败 phase → exit 1；超时 → exit 1（message 含 timeout）

### 事件订阅

```bash
melo watch --events library,playlists
# 或含 player 初始快照
melo watch --events library,player --max-events 1
```

NDJSON 行形如：`{"ok":true,"stream":"library","event":{...}}`。Ctrl+C → exit 0。

**Anti-Pattern：** 仅用 `sleep 30` 等扫库结束——必须 `tasks wait` 和/或 `watch`。

## 7. CLI vs MCP

| 场景 | 选用 |
|---|---|
| 人在终端 / shell 脚本 / CI | **CLI** `melo … --format json` |
| Cursor/Claude 等 tool calling 宿主 | **MCP** `melo-mcp` stdio |
| 长连接事件流 | **CLI** `melo watch`（MCP 一期不暴露 watch） |
| 语义 | **同一表**：HTTP 权威，CLI/MCP 只薄封装 |

MCP 配置摘录见第 9 节与 `docs/mcp.md`。

## 8. 危险面与旁路

| 能力 | 策略 |
|---|---|
| `melo db query "SELECT …"` | **维护旁路**；仅 SELECT；日常曲库走 library API |
| `library organize --apply` | 破坏性落盘；需明确用户意图 |
| `playlist delete` / queue clear | 显式确认；description 标 mutates/destructive |
| 写 SQLite 当主路径 | **禁止** |

## 9. MCP（A3）

构建：

```bash
cargo build -q --bin melo-mcp
# target/debug/melo-mcp
```

宿主示例：

```json
{
  "mcpServers": {
    "melo": {
      "command": "/absolute/path/to/melo-mcp",
      "args": [],
      "env": {
        "MELO_BASE_URL": "http://127.0.0.1:8787"
      }
    }
  }
}
```

一期 allowlist 工具名（与 `src/mcp/tools.rs` / catalog 同构）：

`status`, `play`, `pause`, `toggle`, `next`, `prev`, `stop`, `bootstrap`, `track.content`, `queue.show`, `queue.add`, `queue.select`, `player.skip_next`, `player.skip_prev`, `library.scan`, `library.list`, `library.search`, `library.show`, `library.stats`, `playlist.list`, `playlist.load`, `playlist.preview`, `tasks.show`, `tasks.wait`

- tool result 失败：`isError=true`，text 内 A0 字段 JSON  
- description 含 `starts_server_audio=true|false`  
- **未暴露**：organize apply、db 写、watch 长流  

## 10. 配方（摘要）

完整可复制步骤：`references/recipes.md`。

1. **点歌不出声**：search → queue add → **queue select**（不要 next）  
2. **扫库等待**：library scan → **tasks wait**  
3. **搜库入队并出声**：search → queue add → **play**（显式出声）  

## 11. 故障速查

| 现象 | 处理 |
|---|---|
| exit 3 / `daemon_unavailable` | `melo daemon start`；检查 `MELO_BASE_URL` |
| exit 2 / `usage` | 参数或 `--events` kind 非法 |
| exit 1 / `api_error` | 读 `api_code`+`message`（如 song not found） |
| wait 一直 idle 成功 | 任务已结束或未启动；先 `tasks show` / 再 scan |
| MCP list 无 watch | 预期；用 CLI watch |
| 扬声器突然出声 | 检查是否误调 `next`/`play`；改用 `queue.select` |

## 12. Anti-Patterns（禁止）

1. 主路径 `db query` 当曲库 API  
2. 用 `melo next` / `prev` 当作「静默切到下一首点歌」  
3. 盲 `sleep` 作为扫库/索引完成的唯一策略  
4. 为 MCP 维护私有工具表（必须 `melo tools` / catalog）  
5. 在日志或 skill 正文写真实 token/密码  
6. 在 MCP/CLI 里复制一套 Player 状态机（只走 daemon HTTP）

## 执行清单（Agent 每次控制前）

1. daemon 可用？`daemon status`  
2. `melo tools --format json` 确认命令与 `starts_server_audio`  
3. 选 silent vs audible  
4. 长任务 → wait/watch  
5. 失败按 exit/envelope 分支，不瞎重试出声命令  
