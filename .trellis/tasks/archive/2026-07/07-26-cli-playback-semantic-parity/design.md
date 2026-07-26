# 设计：CLI 播放语义对齐 select/skip

## 1. 目标与边界

- **做**：CLI 暴露与 Web local 一致的「改 current、**不**启动服务器出声」命令。
- **不做**：改 `PlayerService` 默认语义；Web UI；发明第二套 HTTP。
- **权威 API**（已存在）：
  - `POST /api/queue/select` body `{ index }` → `PlayerSnapshot`
  - `POST /api/player/skip-next` / `skip-prev` → `PlayerSnapshot`

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 命令形态 | `melo queue select <index>`；`melo player skip-next` / `skip-prev` | 显式；不覆盖顶层 `next`/`prev` |
| 顶层别名 | **一期不做** `melo skip-next` | 避免与 `next` 混淆；catalog 写清 |
| Client | `ApiClient::queue_select` / `skip_next` / `skip_prev` | 与现有 `post_json` / `post_json_with_body` 一致 |
| 输出 | A0 emit；成功 JSON 含最新 snapshot（含 current） | Agent 可 jq |
| 出声断言 | 集成测契约层：调用 API mock/router，不依赖 mpv 真出声 | 与 Web hardening 分工 |

## 3. 出声语义表（本任务四列）

| 动作 | 改 queue | 改 current | 启动服务器出声 |
|---|---|---|---|
| `queue select` | 否（仅索引定位） | 是 | **否** |
| `player skip-next` | 否（索引步进） | 是 | **否** |
| `player skip-prev` | 否 | 是 | **否** |
| 对照：`next`/`prev`/`queue play` | 视命令 | 是 | **是**（已有，不改） |

## 4. 数据 / 错误 / exit

- 成功：`PlayerSnapshot` 经 `emit_success`（format=json|pretty|human 跟 A0）。
- 业务失败（空队列、越界）：daemon 返回 api_error → envelope `code=api_error` + `api_code`，exit **1**。
- daemon 不可用：exit **3**，`daemon_unavailable`。
- 参数缺失/类型错：clap/用法 → exit **2**。
- 传输/JSON 解析失败：exit **4**（A0 helper）。

## 5. 文件归属

| 路径 | 职责 |
|---|---|
| `src/cli/args.rs` | `QueueCommand::Select { index }`；`PlayerCommand::SkipNext` / `SkipPrev` |
| `src/cli/client.rs` | 三个方法；只加不改无关签名 |
| `src/cli/run.rs` | match 臂绑定；走 emit |
| `src/cli/tools_catalog.rs` | 补三行：`starts_server_audio=false` |
| `tests/cli_remote.rs` 或 `tests/cli_control_plane.rs` | select/skip 后 current 变化 |
| `src/api/**` / `src/domain/player/**` | **只读**；发现语义 bug 回流 Web hardening，本任务不改 |

## 6. 边界与风险

| 风险 | 缓解 |
|---|---|
| Agent 误用 `next` 当 select | skill + catalog 明确；本任务命名 skip-* |
| 与 session-content 抢 `args.rs`/`client.rs` | 块所有权：本任务只动 Queue/Player 枚举与三方法 |
| 测试依赖真扬声器 | 禁止；用 test router / 现有 harness |

## 7. 非目标

- 改 OpenAPI 语义或 path
- 多设备 output mutex（remote 树）
- TUI 键位绑定

## 8. 验证思路

- 起 test daemon：queue 多曲 → select 中位 → snapshot.current_index 变
- skip-next 后 index+1；与 next 路径分离（本任务不测音频 device）
- tools catalog 三字段 false
