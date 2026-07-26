# 设计：Web 订阅库/歌单变更自动刷新

## 1. 目标与决策
扫库、改元数据、改歌单后，Web 列表/详情 **自动刷新**，不必 F5。  
真相来源：daemon `EventBus` → 已有 WS：
- `GET/WS /api/ws/library` → `LibraryEvent`
- `GET/WS /api/ws/playlists` → `PlaylistEvent`  
（`src/domain/events.rs`、`src/api/ws.rs`）

前端现状：`apps/web/src/api/ws.ts` **仅** `connectPlayerWs`（`/api/ws/player`）。本任务扩展订阅 library/playlists，**禁止**「仅靠短轮询当真相」（父 design §5）。

## 2. 事件 → QueryKey 映射
| 事件 | invalidate |
|---|---|
| `LibraryEvent::ScanCompleted` | `libraryKeys` 全部 songs/artists/albums/stats/search |
| `LibraryEvent::SongUpdated` | `libraryKeys.song(id)` + 列表 |
| 其它 library 变体（实施时按 enum 穷尽） | 保守 invalidate `libraryKeys` 根 |
| `PlaylistEvent::PlaylistMutated` | `playlistKeys.all` + 若有 name 则 detail(name) |

## 3. 前端方案
- 新增 `connectLibraryWs` / `connectPlaylistWs` 或通用 `connectJsonWs(path, handlers)` 复用退避重连。
- App 级 hook `useLibraryRealtime()`：挂载于 `AppShell` 或 `LibraryLayout`+`Playlists` 父级；持有 `QueryClient`。
- **防抖 300–500ms**：扫描中可能多事件，合并为一次 invalidate。
- 解析：事件带 `type` tag（serde tag=type）；未知 type 忽略不炸。

## 4. 后端缺口
- 若某写路径未 `publish_*`：本任务 **允许小补** publish 点（library service / playlist service），不重做 EventBus。
- 不改 player WS 协议。

## 5. 与 progress UI
- 进度用 tui/task 通道；本任务只在 **完成/变更事件** 刷列表，避免每 index tick 刷爆。

## 6. 边界
- 无离线缓存、无 EventBus 重写。
- 播放快照仍走 player WS + 3s 降级，本任务不合并通道（可共享 backoff 工具函数）。

## 7. 风险
| 风险 | 缓解 |
|---|---|
| 事件风暴 | 防抖；ScanCompleted 为主 |
| 漏 publish | 审计 scan/add/remove/rename/sync |
| 重连丢事件 | 重连后可选一次 HTTP invalidate 全量 |
| 与 mutation onSuccess 双刷 | 可接受；防抖合并 |
