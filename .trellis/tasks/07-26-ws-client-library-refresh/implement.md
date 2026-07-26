# 实施：Web 订阅库/歌单变更自动刷新

## 依赖
- 后端 WS 路由已注册：`/api/ws/library`、`/api/ws/playlists`（`src/daemon/server.rs` / `ws.rs`）。
- 前端 React Query keys：`apps/web/src/api/library.ts`、`playlist.ts`。
- 父契约：EventBus 为真相；防抖。
- 并行：`library-task-progress-ui`、`smart-playlist-sync`（后者 publish 后应被本任务吃到）。

## 步骤
1. 读 `events.rs` 全变体与 `ws.rs` payload 序列化形状；用浏览器/测试打一条确认 JSON。
2. 扩展 `apps/web/src/api/ws.ts`：通用连接 + library/playlist 辅助；单测 URL/backoff 可复用。
3. 实现 `useLibraryPlaylistRealtime(queryClient)`：订阅两路；防抖 invalidate 映射表。
4. 挂到 `AppShell`（或 library/playlist 布局保证进入即订）。
5. 审计后端 publish 点：scan 完成、song 更新、playlist CRUD/sync；缺口补 `publish_*`。
6. 测试：mock WebSocket 消息 → 断言 `invalidateQueries` 被调（vitest mock queryClient）。
7. 手动：扫库完成后 Songs 列表变；改歌单名后列表变；扫描中 UI 不卡死。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/api/ws.ts` | 扩展 |
| `apps/web/src/features/library/useLibraryRealtime.ts`（名可调） | 新增 hook |
| `apps/web/src/app/AppShell.tsx` | 挂载 |
| `apps/web/src/api/library.ts` / `playlist.ts` | keys 导出确认 |
| `src/api/ws.rs` | 只读/必要时 |
| `src/domain/events.rs` | 只读 |
| `src/domain/library/service.rs` / `playlist/service.rs` | 补 publish |
| `apps/web/src/**/*.test.*` | mock 消息 |

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/api src/features/library src/app
cargo test events
# 手动：scan → 列表更新；playlist add → 详情更新
```

## 风险
- 每 tick invalidate → 必须防抖 + 不订 task 进度当 library 事件。
- 回滚：卸 hook 即回 F5 时代，无 schema 破裂。

## 完成定义
- [ ] 扫库完成后 Songs 等列表自动更新
- [ ] 歌单变更后列表/详情更新
- [ ] 扫描中防抖，UI 不至于卡死
- [ ] mock WS 测试
- [ ] 不靠纯轮询当唯一真相
