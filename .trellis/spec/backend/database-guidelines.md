# 数据库规范

> Melo 中实际使用的 SQLite + SeaORM 约定。

---

## 概述

| 主题 | 实际选择 |
|------|----------|
| 引擎 | SQLite（路径来自配置） |
| ORM | SeaORM `1.1`，`sqlx-sqlite` runtime |
| 连接 | `src/core/db/connection.rs` → `sqlite://{path}?mode=rwc` |
| Bootstrap | `DatabaseBootstrap` 在服务使用 DB 前确保父目录与 migration |
| Entity | 手写 SeaORM 模型，位于 `src/core/db/entities/`（仓库内未使用 sea-orm-cli 生成） |
| Migration | 手写 Rust migration，位于 `src/core/db/migrations/` |

配置路径解析见 `src/core/config/paths.rs` / `Settings.database.path`。

---

## 查询模式

- Domain 包采用 **repository 风格**，例如 `src/domain/library/repository.rs`：
  - 通过 core 辅助函数打开连接
  - 使用 `Entity::find` / `ActiveModel` 插入与更新
  - 失败映射为 `MeloError::Message(...)`
- **Service** 组合 repository 与 settings（如 `src/domain/playlist/service.rs`）。
- 优先使用 **SeaORM 异步 API** 与 Tokio（daemon/app 已是 multi-thread）。
- 共享时间戳辅助：`src/core/db/mod.rs` 的 `now_text()`（Unix 秒的字符串形式）用于文本列。

### 命名（当前表）

来自初始 migration 的示例：

- 表：`artists`、`albums`、`songs`、`playlists`、`playlist_entries`、`artwork_refs`、`player_sessions`、`player_session_items`
- 索引：`idx_*`（如 `idx_player_session_items_session_position`）
- Entity 文件：与表对应的 snake_case 模块名（`src/core/db/entities/songs.rs`）

---

## Migration

### 布局

```text
src/core/db/
├── migrator.rs                 # MigratorTrait + 有序列表
├── bootstrap.rs                # create_dir + connect + Migrator::up
└── migrations/
    ├── mod.rs
    ├── m20260410_000001_initial.rs
    ├── m20260410_000002_player_session.rs
    └── m20260411_000003_ephemeral_playlists.rs
```

### 代码中已体现的规则

1. **文件名 + 模块名** 使用 `mYYYYMMDD_NNNNNN_slug` 风格。
2. 每个 migration 按应用顺序注册到 `src/core/db/migrator.rs`。
3. **Daemon 启动路径** 必须在服务触碰 DB 前调用 bootstrap（`DatabaseBootstrap::init` / `prepare_runtime_database`，见 `src/core/db/bootstrap.rs`）。
4. Migration 是 **命令式 SeaORM Rust migration**，不是外部独立 SQL 文件。
5. 集成覆盖：`tests/db_bootstrap.rs` 在 bootstrap 后检查表/列。

### 如何新增 migration

1. 新增 `src/core/db/migrations/mYYYYMMDD_NNNNNN_name.rs`
2. 在 `migrations/mod.rs` 导出
3. 追加到 migrator 列表
4. 若 schema 变化则更新 entities
5. 补充/调整 `tests/db_bootstrap.rs` 或 domain 测试

---

## 事务

目前没有项目级统一的事务 helper。现有代码多为顺序 SeaORM 操作。若多步写入必须原子，应在 repository/service 边界使用 SeaORM 事务 API，handler 不直接管理事务细节。

---

## 反模式

- 绕过 `core::db::connection` 随意连接 SQLite
- 新的 daemon 入口跳过 bootstrap（会触发 `unable to open database file`）
- 在测试里依赖仅 Windows 非法的路径字符（`<>` 在 macOS APFS 上合法）——应改用「文件当父目录」这类跨平台不可用路径（见 `tests/cli_remote.rs`）

---

## 真实锚点

- `src/core/db/bootstrap.rs`
- `src/core/db/migrator.rs`
- `src/core/db/entities/`
- `src/core/db/migrations/m20260410_000001_initial.rs`
- `tests/db_bootstrap.rs`
