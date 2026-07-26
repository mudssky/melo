# 设计：CLI/WS 事件 watch

## 1. 目标与边界

- **做**：机器可读事件流，Agent 订阅 Library/Playlist（及可选 Player）变更，替代盲轮询。
- **不做**：完整多路复用管理 UI；替换 player snapshot 协议；依赖 ratatui/TUI 绘制。
- **现有 WS**（`src/api/ws.rs`）：
  - `/api/ws/library` → `LibraryEvent` NDJSON/文本帧
  - `/api/ws/playlists` → `PlaylistEvent`
  - `/api/ws/player` → player snapshots
  - `/api/ws/tui` → 聚合（含 active_task）
- 领域类型：`src/domain/events.rs`

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 命令 | `melo watch --events library,playlists[,player]` 或 `melo events watch` | 一期锁定 **`melo watch`** |
| 输出 | **stdout NDJSON**，一行一事件；禁止与 pretty 人话混流 | Agent 友好 |
| 行格式 | `{ "ok": true, "stream": "library", "event": { ... } }` 或事件本体 + 元字段 | implement 锁定一种；skill/MCP 同构 |
| 客户端 | CLI 内薄 WS client（`tokio-tungstenite`/reqwest 已有生态）；可参考 `src/tui` 连接方式但 **零** UI | 不链 ratatui |
| 过滤 | `--events` 多值；非法 kind → usage exit 2 | |
| 生命周期 | 前台阻塞至 SIGINT/SIGTERM；干净退出 exit **0** | |
| 重连 | 一期：断开 exit 1/`code=daemon_unavailable` 或有限次重连（≤3）后失败 | 写清；避免无限静默 |
| 与 A0 | 连接前失败走 envelope；**流式阶段**每行事件不用整页 success envelope 包一层数组 | 文档声明 stream 模式例外 |

## 3. 数据契约

### 3.1 kind 映射

| CLI kind | WS path | 载荷 |
|---|---|---|
| `library` | `/api/ws/library` | `LibraryEvent` |
| `playlists` | `/api/ws/playlists` | `PlaylistEvent` |
| `player` | `/api/ws/player` | PlayerSnapshot（可选一期） |
| `tui` | `/api/ws/tui` | 默认 **不**进一期（过大） |

### 3.2 出声

| 动作 | 改 queue | 改 current | 出声 |
|---|---|---|---|
| watch | 否 | 否 | 否（只读订阅） |

### 3.3 错误

- daemon down / 握手失败：exit 3，单次 JSON envelope（非 NDJSON）
- 非法 events：exit 2
- 中途断开：最后可打一行 `{"ok":false,"code":"daemon_unavailable",...}` 再 exit 1 或 3——**锁定 exit 3** 与「连不上」一致

## 4. 文件归属

| 路径 | 职责 |
|---|---|
| `src/cli/watch.rs`（新建） | 连接、过滤、NDJSON 打印、信号退出 |
| `src/cli/args.rs` | `Command::Watch { events: Vec<String>, ... }` |
| `src/cli/run.rs` | 分发 |
| `src/cli/client.rs` 或 watch 内 | base_url → ws URL 转换（http→ws） |
| `src/cli/tools_catalog.rs` | watch 条目；side_effects: long_running_stream |
| `tests/cli_watch.rs` | mock WS 或集成短生命周期 |
| `src/api/ws.rs` / `domain/events.rs` | **只读** |
| 禁止 | `src/tui/**` 依赖 |

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 与 Web ws-client 双实现 | 共享事件类型；客户端各写各的薄封装可接受 |
| NDJSON 与 `--format pretty` 冲突 | watch 忽略 pretty，强制行模式；help 注明 |
| 测试不稳定 | 优先 mock listener；或 library scan 触发 ScanCompleted |
| 链接 TUI | CI/依赖审查禁止 ratatui in cli watch path |

## 6. 非目标

- 浏览器 EventSource
- 服务端改 event schema
- 多 daemon 扇出

## 7. 验证思路

- 单元：http base → ws url；kind parse
- 集成：一端 watch，一端触发 library 事件，断言一行含 `scan_completed` 或 type 字段
- SIGINT 测可用 timeout 包装
