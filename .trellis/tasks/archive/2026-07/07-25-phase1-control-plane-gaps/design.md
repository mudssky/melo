# 控制面残留补齐 — 技术设计

## 模块改动

```
src/cli/args.rs              # QueueCommand::Add, ConfigCommand, PlayerCommand::Seek
src/cli/run.rs               # 补全 DbCommand::Init/Migrate/Doctor, Config, Queue::Add, Player::Seek 分支
src/cli/config/              # 新建
  mod.rs
  run.rs                     # show/edit/validate
src/cli/db/                  # 若不存在则新建，集中 db 子命令分发（可选）
src/api/system.rs            # 加 config handler
src/api/player.rs            # 加 seek handler
src/daemon/server.rs         # 加 /api/player/seek, /api/system/config route
src/api/docs.rs              # 追加 paths
```

## 关键契约

### `ConfigCommand`（新增 enum）

```rust
#[derive(Debug, Subcommand)]
pub enum ConfigCommand {
    Show,
    Edit,
    Validate,
}
```

- `Show`：加载 `Settings`，序列化为 TOML 输出，secret 字段打码
- `Edit`：解析配置路径，`std::process::Command` 调 `$EDITOR`（默认 `vi`），打开配置文件
- `Validate`：`Settings::load()` 成功即 OK，失败打印错误

### `QueueCommand::Add`

```rust
Add { song_ids: Vec<i64> },
```

调 `HttpClient.post("/api/queue/add", { song_ids })`。

### `PlayerCommand::Seek`

```rust
Seek { target: String },   // "30" | "+5s" | "-10s" | "+1m"
```

解析规则：
- 纯数字 → 绝对秒
- `+N`/`-N` → 相对（支持 `s`/`m` 后缀）
- 调 `POST /api/player/seek { target }`

### `POST /api/player/seek`

```rust
#[utoipa::path(post, path = "/api/player/seek",
    request_body = SeekRequest,
    responses((status = 200, body = ApiResponse<PlayerSnapshot>)))]
pub async fn seek(State(state): State<AppState>, Json(req): Json<SeekRequest>)
    -> Json<ApiResponse<PlayerSnapshot>> {
    // 解析 target -> PlayerService::seek
}
```

`PlayerSessionHandle` 需补 `fn seek(&self, target: SeekTarget)` trait 方法（若不存在）。

### `GET /api/system/config`

返回 `serde_json::Value`，由 `Settings` 序列化，secret 字段在序列化前替换为 `"***"`。
一期无 secret 字段时，直接返回全量配置。

## 兼容性

- `QueueCommand::Add` / `ConfigCommand` / `PlayerCommand::Seek` 均为新增 variant，向后兼容
- `Command::Config` 从裸 variant 改 subcommand，**破坏性变更**：原 `melo config`（无参）迁移到 `melo config show`
- `DbCommand::Init/Migrate/Doctor` 之前 unreachable，补全后行为符合 about 文案

## 回滚

独立 PR，revert 即恢复。
