# 设计：CLI 会话与曲目内容面

## 1. 目标与边界

- **做**：把已有 HTTP/client 能力暴露为 CLI——bootstrap 启动包 + track content（歌词/封面元数据）。
- **不做**：Web 首屏逻辑；改 session 持久化格式；改 DTO 字段。
- **已有锚点**：
  - `GET /api/bootstrap` → `ClientBootstrapSnapshot`（`ApiClient::bootstrap` 已实现）
  - `GET /api/tracks/content?song_id=` → `TrackContentSnapshot`（`ApiClient::track_content` 已实现）
  - 可选后续：`refresh` content（本期可不做 CLI，标非目标）

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| bootstrap 命令名 | `melo bootstrap`（顶层） | 与 `status`（player 快照）区分；与 API path 同名 |
| 备选 | `melo session show` | 若顶层过挤可二级；**一期锁定 `bootstrap`** |
| content 命令名 | `melo track content --song-id <id>` | 清晰；避免 `library content` 与 organize 混 |
| DTO | 原样 serde，不投影瘦身 | Agent 要全字段；human 可再缩 |
| 与 Web | 语义对齐 session-bootstrap / lyrics-cover；**零 UI 代码** | 三树边界 |

## 3. 数据契约

### 3.1 bootstrap 成功

- 输出 `ClientBootstrapSnapshot`（含 `runtime` 播放运行时、默认模式等——以 `src/core/model/playback_runtime.rs` 为准）。
- 用途：Agent/脚本「打开即恢复现场」只读快照，**不**隐式 play、**不**出声。

### 3.2 track content 成功

- 输出 `TrackContentSnapshot`（歌词/封面相关字段以 `track_content` 模型为准）。
- `song_id` 必填；缺失 → usage exit 2。
- 404/不存在 → api_error exit 1。

### 3.3 出声语义

| 动作 | 改 queue | 改 current | 出声 |
|---|---|---|---|
| bootstrap | 否 | 否 | 否 |
| track content | 否 | 否 | 否 |

### 3.4 错误 / exit（A0）

同父表：0 成功 / 2 用法 / 3 daemon 不可用 / 4 传输 / 1 业务。

## 4. 文件归属

| 路径 | 职责 |
|---|---|
| `src/cli/args.rs` | `Command::Bootstrap`；`Command::Track { Content { song_id } }` 或扁平 `TrackContent` |
| `src/cli/run.rs` | 调用已有 client 方法 + emit |
| `src/cli/client.rs` | **原则上不改**（方法已有）；仅当 decode 需对齐 A0 时跟 contract |
| `src/cli/tools_catalog.rs` | 两行：needs_daemon=true，starts_server_audio=false |
| `tests/cli_remote.rs` | mock/harness 断言关键字段存在 |
| `src/api/bootstrap.rs` / `track.rs` | 只读 |

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 与 `status` 混淆 | help/about 写明 bootstrap=客户端启动包；status=player snapshot |
| DTO 过大 | 接受；需要瘦身另开任务 |
| 与 Web session 任务抢 API | 本任务只 CLI；不改 bootstrap handler |

## 6. 非目标

- `track content --refresh` CLI（API 有 refresh 可二期）
- 写入 session / 多设备 session id（remote 树）
- 嵌入 base64 封面大图到 CLI 默认输出（若 DTO 已含路径/摘要则原样）

## 7. 验证思路

- daemon 起：`melo bootstrap --format json | jq '.runtime'`（字段名以实 DTO 为准）
- `melo track content --song-id 1 --format json` 可解析
- daemon down → exit 3 envelope
