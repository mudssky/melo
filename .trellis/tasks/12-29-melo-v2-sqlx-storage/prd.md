# 数据层收敛为单一 sqlx（SQLite + Repository Trait）、Figment 配置与内嵌标签一等能力

## Goal

移除 `rusqlite` 与 `sea-orm` 双套并存，统一为 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层（预留 `postgres` feature 扩展位）；将配置层从旧 `config` crate 迁移至 `Figment`；同步完成个人场景瘦身（砍掉 `authz` 多角色、`share_links` 外链分享、`presence` 在线列表与 `runtime_templates`，收敛 `auth.rs` 为单 Token 个人鉴权；`cli db query` 改用 `sqlx` 只读连接保留；`organize` 延后至后期里程碑），并做实音频文件内嵌元数据/封面/LRC 歌词原子读写。

## Key Decisions

- **配置层**：改用 `Figment`（默认 < TOML < Env < CLI 分层合并 + `#[serde(deny_unknown_fields)]`），清掉 `settings.rs` 里冗余的手写 `.set_default(...)` 样板。
- **个人场景收敛**：移除 `src/daemon/authz.rs`、`src/domain/share/`、`src/domain/player/presence.rs`、`src/core/runtime_templates.rs` 及对应迁移/路由/配置项；保留本机 loopback 免登 + 远端单 Bearer Token 鉴权。
- **内嵌标签写盘安全策略**：编辑标签、封面或 LRC 歌词时默认**原子写回音频文件本体**（先写同目录临时文件 → `lofty` 回读校验完整性 → 原子替换原文件，防止断电或异常写坏无损文件）；同时在配置中提供可选的全局「曲库只读保护开关（`library.read_only`）」，开启时拦截一切写盘操作。
- **SQLite 只读查询保留**：`cli db query` 改为通过 `sqlx` 只读连接池执行，不再依赖 `rusqlite`。

## Checklist

- [ ] 个人场景瘦身：移除 `authz`、`domain/share`、`player/presence`、`runtime_templates`，将 `daemon/auth` 收敛为本机免登 + 远端单 Bearer Token 个人鉴权
- [ ] 配置层替换：用 `Figment` 替换 `config` crate，清理 `settings.rs` 样板并补齐 `library.read_only` 等 v2 配置项
- [ ] 数据层收敛：移除 `sea-orm`、`sea-orm-migration`、`rusqlite`，建立 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层
- [ ] `cli db query` 迁移至 `sqlx` 只读连接并保留测试覆盖
- [ ] 基于 `lofty 0.26.0` 实现内嵌标签、封面与 LRC 歌词原子写回（临时文件校验 + 原子替换）及只读保护开关，补齐单测与集成测试
- [ ] `pnpm qa` 全绿且源码与依赖中无 `sea_orm` / `rusqlite` / `config` 残留
