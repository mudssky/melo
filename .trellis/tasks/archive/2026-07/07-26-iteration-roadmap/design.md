# 设计：迭代路线图跨任务契约

## 1. 目标
在多 Wave 并行时锁定 **语义、事件、归属**，避免 Web/TUI/CLI 再次分叉。

## 2. 播放出声语义表（契约）

| API / 动作 | 改 queue | 改 current | 启动服务器出声 | 典型调用方 |
|---|---|---|---|---|
| `POST /api/player/play` | 否 | 否 | 是 | remote / 设置页服务器出声 |
| `POST /api/player/pause|toggle|stop` | 否 | 否 | 控播放 | 双端 |
| `POST /api/player/next|prev` | 索引 | 是 | **是**（历史语义） | remote |
| `POST /api/player/skip-next|skip-prev` | 索引 | 是 | **否** | Web local |
| `POST /api/queue/play` | 可选 | 是 | **是** | remote 点播 |
| `POST /api/queue/select` | 否 | 是 | **否** | Web local 点播链路 |
| `POST /api/queue/insert` + select | 是 | 是 | **否** | Web `playNow` |
| `POST /api/player/mode` | 否 | 否 | 否 | 循环/随机 |
| `POST /api/player/seek` | 否 | 否 | 否（位置） | 双端 |

**规则**：新增播放相关 API 必须在 PRD 写明上表四列；缺省视为设计不合格。

## 3. 双模式（local / remote）
- 默认 **local**（浏览器 HTMLAudio + `/api/library/songs/{id}/stream`）。
- **remote**：UI 跟 snapshot；进度可插值，权威仍是 daemon。
- 模式切换入口：**设置页**，不进 PlayerBar 主控（防误触清进度）。
- 持久化键：`melo.playbackMode`（已有则复用）。

## 4. 会话与恢复
- 后端：`PlayerSessionStore` + `restore_last_session` 已存在。
- Wave1 `web-session-bootstrap`：首屏 HTTP status/queue 对齐，不另造浏览器权威 queue。
- 损坏 session：过滤缺失 song_id（已有逻辑），UI 显示降级提示即可。

## 5. 事件与实时
- `LibraryEvent` / `PlaylistEvent` 已在 `src/domain/events.rs` 与 WS 侧。
- Wave1 Web 客户端：订阅后 invalidate React Query，禁止「仅轮询当真相」。
- 播放快照通道保持现有 player WS + 3s 降级轮询；本树不推翻。

## 6. Smart playlist
- 现状：sync **no-op** + 文案提示。
- Wave1：sync 必须产生可观察成员变化或明确「0 变更」结果；并 `publish` Playlist 事件。

## 7. 契约与 CI
- 源：utoipa/`src/api/docs.rs` → `pnpm docs:api`。
- 检查：`pnpm docs:api:check`（已有）；Wave0 纳入日常 `qa` 或等价 pre-commit/CI 路径（design 允许：qa 串联或 husky，但 **verify 已含则至少文档要求开发提交前跑 verify**）。
- 新路由未进 OpenAPI = 失败。

## 8. 非目标（全树）
- 多设备 queue 同步
- 云账号 / 移动端
- auto-tag、beets 100% 兼容
- 重写播放后端

## 9. 风险
| 风险 | 缓解 |
|---|---|
| local/remote 回归 | Wave0 硬化 + 冒烟剧本 |
| 并行改 `server.rs`/`args.rs` | 路由块/枚举块所有权 |
| smart sync 误伤静态歌单 | 仅 smart kind；集成测试 |
| 事件风暴 | 合并/防抖 invalidate |
