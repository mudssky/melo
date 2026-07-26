# 设计：多客户端播放会话

> 父 design §3 双播放域。出声表：skip/select 默认不出声；local 浏览器播；remote 全局队列。

## 1. 方案决策

| 决策 | 选择 | 说明 |
|---|---|---|
| API 形态 | **A′：头驱动 + 显式 mode** | 保留路径 `/api/queue/*` 与 skip/select；用头分流 |
| 隔离键 | `X-Melo-Client-Id: <uuid>` | Web 生成并持久 |
| 域判定 | `playback_target=client\|server` 头或 query；**缺省**：有 client 头且 Web local 模式 → client；remote 模式或显式 server → 全局 | 避免「带了 client 头却误写全局」 |
| 持久化一期 | **内存** `DashMap/RwLock<HashMap>` + 空闲 TTL（如 24h） | 刷新可丢私人队列；二期再 SQLite |
| 全局会话 | 仍 `PlayerService` + `PlayerSessionStore` | **仅 server/remote 域** |
| 出声 | Client 域 **永不**调 backend play；只维护队列元数据供 stream | 与 skip/select 语义对齐 |

### 与全局 queue 的硬边界（验收核心）

```
                    ┌─────────────────────────────┐
  remote / server   │  PlayerService (全局唯一)    │ ← mpv/后端出声
  无 client 兼容     │  PlayerSessionStore (SQLite) │
                    └─────────────────────────────┘
                              ▲
                              │ 仅 playback_target=server
                              │ 或无隔离头（legacy）
                    ┌─────────┴───────────────────┐
  local + client_id │ ClientSessionRegistry         │
                    │  per client_id: queue, index,  │
                    │  repeat, shuffle, updated_at  │
                    └─────────────────────────────┘
                              ▲
                              │ 永不写入 PlayerService.queue
                              │ select/skip 只改 client 快照
                              ▼
                         浏览器 HTMLAudio + stream URL
```

**禁止**：local 点歌路径调用 `player.play()` / `play_index` 出声。  
**允许**：显式「推到客厅」API（可二期）：把 client 队列复制到全局——**本任务可不实现**，但 design 留钩子名 `POST /api/player/output/push-queue` 归属 mutex/后续。

## 2. 数据模型

```rust
struct ClientPlaybackSession {
  client_id: String,       // uuid
  queue: Vec<QueueItem>,
  index: usize,
  repeat: RepeatMode,
  shuffle: bool,
  updated_at: Instant,
}

struct ClientSessionRegistry { /* map + ttl reaper */ }
```

- 快照 DTO 与 `PlayerSnapshot` **字段对齐子集**（便于 Web 复用类型），可加 `scope: "client"`  
- 不进 SQLite 一期

## 3. API 行为矩阵

| 操作 | client 域 | server 域（全局） |
|---|---|---|
| queue add/remove/move/clear | 改 ClientSession | 改 PlayerService |
| select_index / skip_next/prev | 改 index，**不出声** | 现有 select/skip，**不出声** |
| play/pause/next（出声） | **404/409 或拒绝**（应走 remote+mutex） | PlayerService + **mutex 检查**（mutex 任务） |
| GET snapshot | 返回该 client 快照 | 全局快照 |

路由实现：handler 入口 `resolve_playback_scope(headers) -> Scope::Client(id) | Scope::Server`。

### 头约定

```
X-Melo-Client-Id: 550e8400-e29b-41d4-a716-446655440000
X-Melo-Playback-Target: client | server   # 可简写；Web local=client, remote=server
```

非法 uuid → 400；过长 id → 400。

## 4. Web

- 启动生成/读取 `melo.clientId`  
- `client.ts` 默认附加 `X-Melo-Client-Id`  
- `playbackStore` / `playNow`：local → target=client；remote → target=server  
- Queue UI 订阅对应 scope 快照（WS 事件需带 scope，或分 channel——实现选简单：snapshot 含 scope）

## 5. 边界

| In | Out |
|---|---|
| Registry、分流、Web 头、双端测、兼容 legacy | output mutex 实现、设备列表、持久化表、多房间 |

## 6. 风险

| 风险 | 缓解 |
|---|---|
| 误把 local 写入全局 | 单测断言 PlayerService.queue 不变 |
| 内存泄漏大量 client | TTL + 上限（如 100 sessions，LRU） |
| WS 广播搅合 | 事件 payload 带 `client_id`/`scope`；客户端过滤 |
| 与 session-bootstrap | bootstrap 先全局；client 恢复二期对齐 iteration 任务 |

## 7. 非目标强调

不把 SQLite 改成多写者；不引入第二 daemon。
