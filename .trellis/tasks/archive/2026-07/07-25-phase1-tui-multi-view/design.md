# TUI 多视图浏览 — 技术设计

## 模块改动

```
src/tui/view/                # 新建：每视图一个模块
  mod.rs                     # ViewKind enum + dispatch
  songs.rs                   # Songs 视图（list + paginate）
  search.rs                  # Search 输入 + 结果
  artists.rs                 # Artists 列表 + 联动
  albums.rs                  # Albums 列表 + 联动
  queue.rs                   # Queue 视图（WS 订阅）
  settings.rs                # Settings 只读
src/tui/app.rs               # FocusArea 扩展 + 当前视图状态
src/tui/ui/sidebar.rs        # 视图列表动态化
src/tui/event.rs             # 新 action：SelectView / SubmitSearch
src/tui/run.rs               # 按 ViewKind dispatch 渲染
tests/tui_multi_view.rs      # 新建
```

## 关键契约

### `ViewKind` enum

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKind {
    Playlists,   // 当前默认
    Songs,
    Artists,
    Albums,
    Queue,
    Search,
    Settings,
    Help,
}
```

### `App` 状态扩展

```rust
pub struct App {
    // 现有...
    pub current_view: ViewKind,
    pub songs_state: Option<SongsState>,
    pub search_state: Option<SearchState>,
    // ...
}
```

懒加载：进入视图时才拉数据，离开时保留状态。

### 视图切换交互（§12.2）

- `Tab`：在当前视图的焦点区域循环（视图内行为不变）
- `1`-`8`：直接切视图（复用 keymap，映射到 `ActionId::SelectView(N)`）
- `/`：进入 Search 视图并聚焦输入框（已有 `OpenSearch`）
- `?`：Help（已有）

### 数据接入（依赖后端）

| 视图 | API | 频率 |
|---|---|---|
| Songs | `GET /api/library/songs?limit=&offset=` | 进入时拉，滚动分页 |
| Search | `GET /api/library/search?query=` | 提交时拉 |
| Artists | `GET /api/library/artists` | 进入时拉一次 |
| Albums | `GET /api/library/albums` | 进入时拉一次 |
| Queue | `WS /api/ws/player`（已有） | 订阅 |
| Settings | `GET /api/system/config` | 进入时拉一次 |

## 兼容性

- `current_view` 默认 `Playlists`，现有 playlist-first 行为不变
- keymap 扩展只新增 `SelectView`，不改现有绑定
- `sidebar.rs` 视图列表从硬编码改为 `ViewKind::all()`

## 回滚

独立 PR，revert 即恢复 playlist-first 单视图。
