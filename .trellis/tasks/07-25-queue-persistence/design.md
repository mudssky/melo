# Queue 持久化与会话恢复 — 设计

## 目标
daemon 重启后恢复：queue（顺序+曲目 id）、queue_index、position（尽力）、repeat/shuffle。

## 存储选型
- **SQLite 表**（与 songs 同库），优于文件：
  - 原子、易迁移、可被 db doctor 检查
- 新表 `player_session`：
  - id (singleton=1), queue_json (曲 id 数组), index, position_seconds, repeat, shuffle, saved_at

## 时机
- 变更防抖保存：queue/index/mode 变化后 500ms 写一次
- 进度：每 2s 或 seek 时写 position
- 关闭/信号：SIGTERM/SIGINT flush 一次

## 加载
- daemon 启动 bootstrap 之后、player service 初始化时读
- 校验：song_id 仍存在；缺失则过滤并记录 warn
- 可配置：`player.persist_queue = true`（默认开），关闭则纯内存

## 与现有 session recovery
- 若已有 session 恢复逻辑，合并而非重复
- doctor 增加「session 完整性」检查

## 风险
- 大 queue 序列化开销（数万首少见，按需优化）
- 跨版本 schema 迁移

## 非目标
- 多设备同步
- 浏览器侧权威


## 现状审计（2026-07-25）
仓库**已有**大量 session 持久化骨架，不要从零重写：
- migration：`src/core/db/migrations/m20260410_000002_player_session.rs`（player_sessions + player_session_items）
- entity：`src/core/db/entities/player_sessions.rs` / `player_session_items.rs`
- store：`src/domain/player/session_store.rs`
- daemon：`src/daemon/app.rs` 的 `with_backend_and_session_store` / `spawn_session_save_loop` / `restore_persisted_session`
- 配置：`player.restore_last_session`（默认 true）

### 本任务应收敛的缺口（实现前必须 grep 确认）
1. 是否完整覆盖：queue 顺序、index、position、repeat、shuffle
2. 防抖间隔是否符合 design（变更 500ms / 进度 2s / SIGTERM flush）
3. song_id 缺失过滤 + warn
4. doctor 是否检查 session 完整性
5. 配置名是否与 design 对齐（`persist_queue` vs 现有 `restore_last_session`——**优先复用现有配置名，不无故重命名**）
6. 集成测试：重启后恢复；损坏清理；关闭开关后不恢复
7. 若已全部满足：补测试 + 文档，**不要重复造表**

## 文件归属（own_files）
- **可改**：`src/domain/player/session_store.rs`、`src/domain/player/service.rs`（session 相关）、`src/daemon/app.rs`（session loop）、`src/core/db/migrations/**`（仅 session 相关）、`src/core/db/entities/player_session*`、`src/core/config/settings.rs`（player session 配置）、`src/api/system.rs`（config 暴露相关字段）、`tests/**session*` / `tests/player_*`
- **禁止**：`apps/web/**`、playlist/library API 主体、TUI 主体
