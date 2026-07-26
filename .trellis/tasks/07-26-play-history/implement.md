# 实施：最近播放与播放历史

## 依赖
- DB migrator：`src/core/db/migrations` / `migrator.rs` 现有模式。
- `PlayerService` 切歌点（`src/domain/player/service.rs`）。
- Library API 风格（`src/api/library.rs`）、Web library 路由（`apps/web/src/app/routes.tsx`、`features/library`）。
- 不依赖 remote 鉴权。

## 步骤
1. 新增 migration：`play_history` 表 + 索引；entity/repository 方法 `upsert_play`、`list_recent(limit)`、`prune(max)`。
2. `LibraryService` 或独立 `PlayHistoryService` 封装；Player 在 current 变化钩子调用（注意测试 Noop backend）。
3. API：`GET /api/library/recent`；`server.rs` 本任务路由块；`docs.rs` + `pnpm docs:api`。
4. CLI 可选 `melo library recent`（非必须）。
5. Web：`RecentPage` + nav；`fetchRecent` hook；TrackRow 操作复用。
6. 测试：写入去重、排序、上限 prune、删歌级联；Web mock 列表。
7. 手动：播两首 → 刷新最近 → playNow。

## 主要文件
| 路径 | 动作 |
|---|---|
| `src/core/db/migrations/*` | 新表 |
| `src/core/db/entities/**` | 若 codegen/手写实体 |
| `src/domain/library/repository.rs` 或新 repo | CRUD |
| `src/domain/player/service.rs` | 写入钩子 |
| `src/api/library.rs` / `docs.rs` / `daemon/server.rs` | API |
| `apps/web/src/api/library.ts` | client |
| `apps/web/src/features/library/RecentPage.tsx` | UI |
| `apps/web/src/app/routes.tsx` | 路由 |
| `**/tests*` | 单测 |

## 验证
```bash
cargo test play_history
cargo test recent
pnpm docs:api:check
pnpm --filter @melo/web exec vitest run src/features/library
```

## 风险
- 钩子死锁/重入：勿在持 player 锁时同步慢 SQL；spawn。
- 回滚：migration down（若支持）或忽略表；卸钩子与路由。

## 完成定义
- [x] 播放/切歌后出现在最近（每歌一行 upsert played_at）
- [ ] Web 列表 playNow/入队（本 worker defer）
- [x] 上限与级联删除行为有测
- [x] OpenAPI 已登记
- [x] 无云同步/社交范围蔓延
