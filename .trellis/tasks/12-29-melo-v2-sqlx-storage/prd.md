# 数据层收敛为单一 sqlx（SQLite + Repository Trait）、Figment 配置与内嵌标签一等能力

## Goal

移除 `rusqlite` 与 `sea-orm` 双套并存，统一为 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层（预留 `postgres` feature 扩展位）；将配置层从旧 `config` crate 迁移至 `Figment`；同步完成个人场景瘦身（砍掉 `authz` 多角色、`share_links` 外链分享、`presence` 在线列表与 `runtime_templates`，收敛 `auth.rs` 为单 Token 个人鉴权；`cli db query` 改用 `sqlx` 只读连接保留；`organize` 延后至后期里程碑），并做实音频文件内嵌元数据/封面/LRC 歌词原子读写。

## Key Decisions

- **配置层**：改用 `Figment`（默认 TOML 格式，`默认值 < config.toml < MELO_*__* 环境变量` + `#[serde(deny_unknown_fields)]`），清掉 `settings.rs` 样板与 `config.example.toml` 冗余键。
- **个人场景收敛**：移除 `src/daemon/authz.rs`、`src/domain/share/`、`src/api/shares.rs`、`src/domain/player/presence.rs`、`src/core/runtime_templates.rs`、`src/domain/library/organize.rs` 及 `minijinja` 依赖；保留本机 loopback 免登 + 远端单 Bearer Token 鉴权。
- **数据层**：纯 `sqlx` SQLite（bootstrap 持久化开启 WAL、写事务统一 `BEGIN IMMEDIATE` 避免锁升级 `SQLITE_BUSY`、FTS5 全文索引、`migrations/sqlite/` + `migrations/postgres/` 扩展位与 `--features postgres`），新增 `src/core/db/traits.rs` Repository Trait 隔离层，表结构不兼容 `beets`。
- **内嵌标签写盘安全策略**：`src/domain/library/tag_writer.rs` 实现同目录临时文件 → `lofty 0.26` 写盘 → 回读校验 → 原子 `rename` 替换，并受 `library.read_only` 全局开关保护。

## Checklist

- [x] 个人场景瘦身：移除 `authz`、`domain/share`、`player/presence`、`runtime_templates` 与延后的 `organize`，将 `daemon/auth` 收敛为本机免登 + 远端单 Bearer Token 个人鉴权
- [x] 配置层替换：用 `Figment` 替换 `config` crate，精简 `config.example.toml` 并补齐 `library.read_only`、`player.exclusive_mode`、`player.output_device`
- [x] 数据层收敛：移除 `sea-orm`、`sea-orm-migration`、`rusqlite`，建立 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层
- [x] `cli db query` 迁移至 `sqlx` 只读连接并保留测试覆盖
- [x] 基于 `lofty 0.26.0` 实现内嵌标签、封面与 LRC 歌词原子写回（临时文件校验 + 原子替换）及只读保护开关，补齐单测、集成测试与真实 `/mnt/data/MusicLibrary` 冒烟测试
- [x] `pnpm qa` 全绿且源码与依赖中无 `sea_orm` / `rusqlite` / `config` / `minijinja` 残留

## Verification & Spec Review

- **规范复核**：本次完成存储层与配置层基础设施换底，已遵循 `project-standards`（`Figment`、`sqlx`、Repository Trait 隔离）与 `AGENTS.md` 独立 `tests.rs` 单测规范；SQLite `BEGIN IMMEDIATE` 与原子写盘模式均已内聚于核心模块与注释，无需额外新增 `.trellis/spec/` 文档。
- **验证命令**：
  - `cargo clippy --all-targets --no-deps -- -D warnings`（0 告警）
  - `pnpm qa`（Rust 268 单测 + 全量集成测试 + TS 119 测试 + `docs:api:check` 全部通过）
  - `cargo test --test real_library_smoke`（真实 `/mnt/data/MusicLibrary` 只读专辑扫库 + FTS5 检索 + 真实 FLAC/M4A 临时副本原子写回验证通过）
