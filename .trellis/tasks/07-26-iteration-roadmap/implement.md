# 实施地图：迭代路线图

## 推荐开发顺序
1. **Wave0 并行**：`web-playback-hardening` ∥ `api-contract-ci`
2. **Wave0 收口**：`acceptance-smoke`（依赖上两者稳定接口）
3. **Wave1 并行**：`web-session-bootstrap` ∥ `ws-client-library-refresh` ∥ `smart-playlist-sync`
4. **Wave1 可后**：`library-task-progress-ui`
5. **Wave2 按需并行**：`batch-library-ops` ∥ `play-history`；`web-lyrics-cover`；`organize-workflow`
6. **Wave3**：Web/库稳后 `official-plugin-providers` → `desktop-tauri-pack`

## 文件所有权（默认）

| 区域 | 主责任务 |
|---|---|
| `apps/web/src/features/player/**` | web-playback-hardening（其后 session/lyrics 增量） |
| `apps/web/src/api/**` + `stores/playbackStore.ts` | hardening / session-bootstrap 协商；契约以 design 语义表为准 |
| `apps/web/src/features/library/**` | ws-refresh、batch、progress、lyrics-cover |
| `apps/web/src/features/playlists/**` | smart-sync UI、batch 入歌单 |
| `src/api/docs.rs` + openapi 脚本 | api-contract-ci |
| `src/api/player.rs` `queue.rs` 播放语义 | hardening 若需修；其后任务只增量 |
| `src/domain/playlist/**` smart sync | smart-playlist-sync |
| `src/domain/events.rs` `src/api/ws.rs` | ws-client（前端为主；后端仅补事件缺口） |
| `src/domain/player/session_store*` | session-bootstrap 只消费，不改存储除非 bug |
| `scripts/**` 冒烟 | acceptance-smoke |
| `src-tauri/**` `scripts/prepare-desktop*` | desktop-tauri-pack |
| `src/domain/plugin/**` lyrics providers | official-plugin-providers |

### 共享文件写守卫
- `src/daemon/server.rs`：只改本任务路由块
- `src/cli/args.rs`：只改本任务 Command 枚举块
- `src/api/docs.rs`：只登记本任务路径
- 冲突时：先合 Wave0 契约，再合业务

## 父任务完成定义
- 子任务按 Wave 归档；父任务在 **Wave0+1 主路径完成** 或达令宣布阶段结束后 `finish`/`archive`
- 父任务本身无代码 commit 要求（可随 docs 备忘提交）

## 验证总闸
- 各子任务自带验收
- 合并 dev 前：`pnpm qa`；涉及 API 时 `pnpm docs:api:check` 或 `pnpm verify`
