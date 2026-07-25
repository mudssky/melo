# Library 管理面补齐 — 技术设计

## 模块边界

```
src/api/library.rs          # 新建：HTTP handlers
src/cli/library/            # 新建：CLI 子命令分发
  mod.rs
  run.rs                    # LibraryCommand -> HttpClient 调用
src/cli/args.rs             # 改：Command::Library { command: LibraryCommand }
src/daemon/server.rs        # 改：追加 /api/library/* route 块
src/api/docs.rs             # 改：追加 library paths
```

## 数据流

```
melo library search "artist:LISA"
  └─> HttpClient.get("/api/library/search?query=artist:LISA")
       └─> api::library::search(State, Query)
            └─> LibraryService::list_by_query(SmartQuery::parse(query))
                 └─> repository::list_by_query -> Vec<SongRecord>
            └─> ApiResponse::ok(SearchResponse { songs, total })
```

## 关键契约

### `LibraryCommand` enum（新增）

```rust
#[derive(Debug, Subcommand)]
pub enum LibraryCommand {
    Scan { path: String },
    List { #[arg(long)] limit: Option<u32>, #[arg(long)] offset: Option<u32> },
    Search { query: String },
    Show { id: i64 },
    Stats,
    Organize {
        #[arg(long, conflicts_with="apply")] preview: bool,
        #[arg(long)] apply: bool,
        #[arg(long)] song: Option<i64>,
        #[arg(long)] rule: Option<String>,
    },
}
```

### HTTP handler 签名（示例）

```rust
#[utoipa::path(
    get, path = "/api/library/search",
    params(("query" = String, Query, description = "Smart query")),
    responses((status = 200, body = ApiResponse<SearchResponse>))
)]
pub async fn search(
    State(state): State<AppState>,
    Query(q): Query<SearchQuery>,
) -> Json<ApiResponse<SearchResponse>> { ... }
```

### 分页契约

`List` / `Search` 支持 `limit` / `offset`，返回 `{ items, total, limit, offset }`。

### organize 行为

- `--preview`（默认）：调 `preview_organize`，输出 song_id/原路径/目标路径/命中规则/跳过原因
- `--apply`：调 `apply_organize`，原子提交，失败回滚
- `--song <id>`：单曲维度；省略则全库

## 兼容性

- `Command::Library` 从裸 variant 改为 subcommand，**破坏性变更**：原 `melo library`（无参）行为迁移到 `melo library scan .` 或提示
- 现有 `melo <file>` direct-open 不受影响（走 `dispatch.rs` 早分流）

## 回滚

独立 PR，revert 即恢复裸 `Library` variant。
