# Playlist 管理面补齐 — 技术设计

## 模块改动

```
src/domain/playlist/repository.rs   # 补 delete_static / rename_static / remove_songs
src/domain/playlist/service.rs      # 补 delete / rename / remove_songs / load
src/api/playlist.rs                 # 扩展 CRUD/load/sync handlers
src/cli/playlist/                   # 新建 CLI 分发
  mod.rs
  run.rs
src/cli/args.rs                     # 扩展 PlaylistCommand
src/daemon/server.rs                # 追加 /api/playlists/* route
src/api/docs.rs                     # 追加 paths
```

## 关键契约

### repository 新增方法

```rust
pub async fn delete_static(&self, name: &str) -> MeloResult<u64>;
pub async fn rename_static(&self, old: &str, new: &str) -> MeloResult<()>;
pub async fn remove_songs(&self, name: &str, song_ids: &[i64]) -> MeloResult<u64>;
```

`rename` 需检查新名称不冲突（`playlist_conflict` 错误码）。

### service `load` 行为

```rust
pub async fn load_to_queue(
    &self,
    name: &str,
    mode: LoadMode,        // Append | Replace
    player: &PlayerService,
) -> MeloResult<()>;
```

- `Replace`：先 `queue.clear`，再 `queue.insert` 全部
- `Append`：追加到队尾
- smart 歌单：`preview` 解析后同 static 处理

### HTTP 统一视图响应

```rust
#[derive(ToSchema, Serialize)]
pub struct PlaylistSummary {
    pub name: String,
    pub kind: String,       // "static" | "smart" | "ephemeral"
    pub count: usize,
    pub description: Option<String>,
}
```

复用 `PlaylistService::list_all` 已有逻辑。

### CLI `PlaylistCommand` 扩展

```rust
pub enum PlaylistCommand {
    List,
    Show { name: String },
    Create { name: String, #[arg(long)] desc: Option<String> },
    Delete { name: String },
    Rename { old: String, new: String },
    Add { name: String, song_ids: Vec<i64> },
    Remove { name: String, song_ids: Vec<i64> },
    Load { name: String, #[arg(long)] append: bool, #[arg(long)] replace: bool, #[arg(long)] play: bool },
    Preview { name: String },
    Sync { name: Option<String> },
    Promote { source_key: String, new_name: String },   // 已有
    Cleanup { #[arg(long)] expired: bool },             // 已有
}
```

## 数据流（load --play 示例）

```
melo playlist load Favorites --replace --play
  └─> HttpClient.post("/api/playlists/Favorites/load?mode=replace&play=true")
       └─> api::playlist::load(State, Path, Query)
            └─> PlaylistService::load_to_queue("Favorites", Replace, player)
                 ├─> repository::preview_static / smart 解析
                 ├─> PlayerService::clear_queue
                 ├─> PlayerService::insert_items
                 └─> PlayerService::play_index(0)   # if play=true
```

## 兼容性

- `PlaylistCommand` 扩展是 **向后兼容**（新增 variant）
- 现有 `Promote`/`Cleanup` 行为不变
- `/api/playlists/preview|play|play-command` 不动，只追加新路由

## 回滚

独立 PR，revert 即恢复 Promote/Cleanup-only。
