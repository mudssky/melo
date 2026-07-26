# 设计：Smart 歌单真实 sync

## 1. 目标与决策
去掉 phase1 **sync no-op**；smart 歌单按规则重算成员，结果可解释，并 `publish` Playlist 事件。  
静态歌单调 sync → **明确错误**（推荐）或 document 的 no-op；禁止静默假装成功却改静态成员。

## 2. 现状
- API：`POST /api/playlists/sync` 固定 `noop: true`，message phase1（`src/api/playlist.rs`）。
- CLI：`PlaylistCommand::Sync` 打印 no-op note（`src/cli/playlist/run.rs`、`args.rs`）。
- Smart 定义：`settings.playlists.smart: BTreeMap<name, SmartPlaylistDefinition{query}>`（配置驱动）。
- 预览：`PlaylistService::preview` 对 smart 走 `SmartQuery::parse` + `library_repository.list_by_query`。
- 列表 count：smart 已按 query count，但 **无持久 members 表同步**（需确认 repository 是否另有 smart 物化；若纯配置预览，则 sync 的「成员」= 物化到 DB 静态副本 **或** 仅校验 query 并返回 matched 统计）。

## 3. 方案决策（定稿方向）
**优选 A — 物化到 DB playlist（kind=smart 或影子 static）**：  
若产品期望「sync 后可离线按成员操作/加歌限制」，则：
1. 解析 smart query  
2. `list_by_query` 得目标 song_id 集  
3. 与已存 entries diff  
4. 事务 replace/add/remove  
5. `PlaylistEvent::PlaylistMutated { action: Synced 或 Updated }`  
6. 返回 `{ name, noop: false, added, removed, total, message }`

**若当前 smart 完全不落 members**：sync 仍须返回 **可观察** `{ matched, added:0, removed:0, total }` 且 **去掉谎称可用的 no-op 文案**；并在 design 实施中选定是否引入物化表。  
**本任务默认推进物化**：否则「成员与规则一致」难测；静态表结构 `playlist_entries` 可复用，playlist.kind=`smart` 行由 sync 维护，禁止 UI 手改 members（add API 对 smart 返错）。

## 4. API 响应形状（替换）
```json
{
  "name": "Aimer",
  "kind": "smart",
  "noop": false,
  "added": 3,
  "removed": 1,
  "total": 42,
  "message": "synced"
}
```
- 0 变更：`noop: true` **仅表示无 diff**，message=`unchanged`，不是「功能未实现」。
- 静态：`400 invalid_request` code `playlist_not_smart` 或等价。

## 5. 并发
- 同一 name 单 flight（tokio Mutex map 或 DB 事务）。
- sync 中禁止无保护 delete playlist。

## 6. Web
- `PlaylistDetailPage`：smart 显示「同步」按钮 → 调 sync → invalidate detail。
- 与 `ws-client-library-refresh`：吃 Playlist 事件自动刷新。

## 7. 边界
- 不追求 beets 查询 100% 兼容；`SmartQuery` 现有语法为准。
- 无分布式调度。

## 8. 风险
| 风险 | 缓解 |
|---|---|
| 误同步静态 | kind 门闩 + 测 |
| 大库全表 diff 慢 | 测中等集；后续可增量 |
| 配置改名丢物化 | 文档：删旧 smart 配置需手动清理 DB 行 |
| CLI 文案过期 | 同步改 help |
