# 实施：Smart 歌单真实 sync

## 依赖
- `SmartQuery` / `list_by_query` / `preview` 已可用（`src/domain/playlist/query.rs`、repository）。
- EventBus `PlaylistEvent`（`src/domain/events.rs`）。
- 父契约：仅 smart；0 变更可 noop 但语义是 unchanged。
- 并行：`ws-client-library-refresh` 消费事件；本任务负责 publish。
- OpenAPI：改 `PlaylistSyncResponse` 后跑 docs 检查。

## 步骤
1. 读 `PlaylistRepository`：确认 smart 是否已有 DB 行；设计物化策略（create-if-missing kind=smart）。
2. 实现 `PlaylistService::sync_smart(name: Option<&str>)`：
   - None = 同步配置中全部 smart；
   - Some = 单名；静态名报错。
3. diff members 事务写；`publish` mutated；返回 added/removed/total。
4. 改 `src/api/playlist.rs` sync handler；去掉 phase1 恒 true。
5. 改 CLI help 与 `run.rs` 提示；JSON 打印新字段。
6. 集成测：配置 smart query 夹具库 → sync → preview/list entries 一致 → 再 sync unchanged。
7. Web：详情页同步按钮 + mutation hook（`apps/web/src/api/playlist.ts`）。
8. `pnpm docs:api:check`；相关 `cargo test`。

## 主要文件
| 路径 | 动作 |
|---|---|
| `src/domain/playlist/service.rs` | sync_smart |
| `src/domain/playlist/repository.rs` | 物化/diff |
| `src/domain/playlist/query.rs` | 复用 |
| `src/api/playlist.rs` | 响应与 handler |
| `src/api/docs.rs` | schema |
| `src/cli/playlist/run.rs` / `args.rs` | UX |
| `src/domain/events.rs` | 若需新 action 变体 |
| `apps/web/src/features/playlists/PlaylistDetailPage.tsx` | 按钮 |
| `apps/web/src/api/playlist.ts` | client |
| `**/playlist*tests*` | 测 |

## 验证
```bash
cargo test playlist
cargo test sync_smart
pnpm docs:api:check
pnpm --filter @melo/web exec vitest run src/features/playlists
# 手动：配置 smart → curl -X POST /api/playlists/sync?name=... → 看 added/total
```

## 风险
- 大事务锁库：单 playlist 事务；失败回滚。
- 回滚代码可恢复 no-op **禁止**作为长期状态；应用修复前可 feature gate 但不默认。

## 完成定义

- [x] smart sync 后成员与规则一致（物化或等价可测断言）
- [x] 响应含 added/removed/total；0 变更语义为 unchanged
- [x] 静态调 sync 明确错误
- [x] CLI/HTTP 一致（Web 按钮 defer）
- [x] 变更后 Playlist 事件可被订阅（Synced action）
- [x] 集成测试通过；OpenAPI schema 字段已扩展
