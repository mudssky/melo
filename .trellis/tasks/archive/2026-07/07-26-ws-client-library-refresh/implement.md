# 实施：Web 订阅库/歌单变更自动刷新

## 依赖
- 后端 WS 路由已注册：`/api/ws/library`、`/api/ws/playlists`（`src/daemon/server.rs` / `ws.rs`）。
- 前端 React Query keys：`apps/web/src/api/library.ts`、`playlist.ts`。
- 父契约：EventBus 为真相；防抖。
- 并行：`library-task-progress-ui`、`smart-playlist-sync`（后者 publish 后应被本任务吃到）。

## 步骤
1. [x] 读 `events.rs` 全变体与 `ws.rs` payload 序列化形状；用浏览器/测试打一条确认 JSON。
2. [x] 扩展 `apps/web/src/api/ws.ts`：通用连接 + library/playlist 辅助；单测 URL/backoff 可复用。
3. [x] 实现 `useLibraryPlaylistRealtime(queryClient)`：订阅两路；防抖 invalidate 映射表。
4. [x] 挂到 `AppShell`（或 library/playlist 布局保证进入即订）。
5. [x] 审计后端 publish 点：scan 完成、song 更新、playlist CRUD/sync；缺口补 `publish_*`。
   - ScanCompleted / PlaylistMutated CRUD 已 publish；SongUpdated 为预留未写路径，前端已处理。
6. [x] 测试：mock WebSocket 消息 → 断言 `invalidateQueries` 被调（vitest mock queryClient）。
7. [ ] 手动：扫库完成后 Songs 列表变；改歌单名后列表变；扫描中 UI 不卡死。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/api/ws.ts` | `connectJsonWs` + library/playlist |
| `apps/web/src/features/library/libraryRealtime.ts` | 解析/防抖/hook |
| `apps/web/src/features/library/libraryRealtime.test.ts` | mock 消息 |
| `apps/web/src/app/AppShell.tsx` | 挂载 |
| `apps/web/src/api/library.ts` / `playlist.ts` | keys 复用（未改） |
| 后端 | 只读，未改 schema |

## 验证
```bash
pnpm --filter @melo/web test
pnpm --filter @melo/web typecheck
```

## 风险
- 每 tick invalidate → 必须防抖 + 不订 task 进度当 library 事件。
- 回滚：卸 hook 即回 F5 时代，无 schema 破裂。

## 完成定义
- [x] 扫库完成后 Songs 等列表自动更新（事件→invalidate；待手动确认）
- [x] 歌单变更后列表/详情更新（同上）
- [x] 扫描中防抖，UI 不至于卡死（400ms debounce 单测）
- [x] mock WS 测试
- [x] 不靠纯轮询当唯一真相

## Implementation notes (2026-07-26)

### 前端
1. `connectJsonWs` 通用退避重连；`connectLibraryWs` / `connectPlaylistWs` / `connectPlayerWs` 复用。
2. `useLibraryPlaylistRealtime`：两路订阅 + 400ms 防抖 + 重连 open 补全量 invalidate。
3. 事件映射：`scan_completed`/`song_updated` → `libraryKeys`；`playlist_mutated` → `playlistKeys`。
4. 未知 type 静默忽略。

### 后端
- 审计：`scan_paths` 发 ScanCompleted；playlist create/add/delete/rename/remove 发 PlaylistMutated。
- SongUpdated 仍为预留；前端可解析但服务端未 publish（无写路径 bug）。

### 测试
- 83/83 通过；typecheck 通过。
