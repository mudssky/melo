# 数据库规范

> Melo 中实际使用的 SQLite + `sqlx` 约定。

---

## 概述

| 主题 | 实际选择 |
|------|----------|
| 引擎 | SQLite（路径来自配置，WAL 模式） |
| 驱动 / 查询层 | `sqlx`（`sqlite` runtime，直接执行参数化 SQL，无 ORM 魔法） |
| 连接池 | `src/core/db/connection.rs` → 进程/运行时级共享 `SqlitePool` 注册表 |
| Bootstrap | `DatabaseBootstrap` 在服务使用 DB 前确保父目录与 `sqlx::migrate!` |
| Migration | 独立 SQL 文件，位于 `migrations/sqlite/`，按时间戳顺序执行 |
| 维护工具 | `src/core/db/maintenance.rs`（`VACUUM INTO` 在线热备、优雅停机 WAL checkpoint） |

配置路径解析见 `src/core/config/paths.rs` / `Settings.database.path`（统一受 `MELO_DATA_DIR` 锚定）。

---

## 查询模式

- Domain 包采用 **repository 风格**，例如 `src/domain/library/repository/`、`src/domain/playlist/repository.rs`：
  - 通过 `crate::core::db::connection::open_pool` 获取共享 `SqlitePool`
  - 使用 `sqlx::query` / `sqlx::query_as` / `sqlx::QueryBuilder` 执行参数化查询，严禁拼接不可信 SQL
  - 失败映射为 `MeloError::Message(...)`
- **Service** 组合 repository 与 settings（如 `src/domain/library/service.rs`、`src/domain/playlist/service.rs`）。
- 列表与搜索统一走 SQL 分页 + FTS5（`songs_fts` `trigram` 分词器），避免全表拉进内存。
- 共享时间戳辅助：`src/core/db/mod.rs` 的 `now_text()`（Unix 秒的字符串形式）用于文本列。

### 命名（当前表）

- 表：`artists`、`albums`、`songs`、`songs_fts`、`playlists`、`playlist_entries`、`artwork_refs`、`library_roots`、`play_history`、`player_sessions`、`player_session_items`、`auth_sessions`
- 索引：`idx_*`（如 `idx_songs_title_id`、`idx_library_roots_path`、`idx_auth_sessions_expires_at`）

---

## Migration

### 布局

```text
migrations/sqlite/
├── 20261229000001_initial.sql
├── 20261229000002_library_roots.sql
├── 20261229000003_library_indexes.sql
└── 20261229000004_auth_sessions.sql

src/core/db/
├── mod.rs
├── bootstrap.rs        # create_dir + open_pool + sqlx::migrate!
├── connection.rs       # 共享 SqlitePool 注册表与 PRAGMA 配置
├── maintenance.rs      # backup (VACUUM INTO) + WAL checkpoint
└── traits.rs           # 存储抽象 trait
```

### 代码中已体现的规则

1. **文件名** 使用 `YYYYMMDDNNNNNN_slug.sql` 风格，放在 `migrations/sqlite/` 下。
2. `src/core/db/bootstrap.rs` 使用 `sqlx::migrate!("./migrations/sqlite")` 编译期嵌入并按顺序执行。
3. **Daemon 启动路径** 必须在服务触碰 DB 前调用 bootstrap（`DatabaseBootstrap::init` / `prepare_runtime_database`）。
4. Migration 是 **幂等/向前演进的纯 SQL 文件**，严禁篡改已发布的旧 migration 内容。
5. 集成覆盖：`tests/integration/` 负责验证 bootstrap 后的表结构、索引与查询契约。

### 如何新增 migration

1. 在 `migrations/sqlite/` 下新增 `YYYYMMDDNNNNNN_name.sql`
2. 在对应 repository 中使用参数化 SQL 读写新表/新列
3. 补充或更新单元测试 / 集成测试验证 schema 与边界行为

---

## 事务

多步写入需要原子性时，在 repository 边界通过 `pool.begin().await` 开启 `sqlx` 事务，完成全部写入后 `tx.commit().await`；HTTP handler 不直接管理数据库连接或事务细节。

---

## 反模式

- 绕过 `core::db::connection` 每次请求新建未复用的 SQLite 连接池
- 新的 daemon 入口跳过 bootstrap（会触发 `unable to open database file` 或缺表）
- 在测试里依赖仅 Windows 非法的路径字符（`<>` 在 macOS APFS 上合法）——应改用「文件当父目录」这类跨平台不可用路径

---

## 真实锚点

- `src/core/db/bootstrap.rs`
- `src/core/db/connection.rs`
- `src/core/db/maintenance.rs`
- `migrations/sqlite/`
- `src/domain/library/repository/`
