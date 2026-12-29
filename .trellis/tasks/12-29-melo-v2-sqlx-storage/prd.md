# 数据层收敛为单一 sqlx（SQLite + Repository Trait）与内嵌标签一等能力

## Goal

移除 `rusqlite` 与 `sea-orm` 双套并存，统一为 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层（预留 `postgres` feature 扩展位）；同步完成个人场景瘦身（砍掉 `authz` 多角色、`share_links` 外链分享、`presence` 在线列表与 `runtime_templates`，收敛 `auth.rs` 为单 Token 个人鉴权；`cli db query` 改用 `sqlx` 只读连接保留；`organize` 延后至后期里程碑），并做实音频文件内嵌元数据/封面/LRC 歌词读写。

## Checklist

- [ ] 个人场景瘦身：移除 `authz`、`domain/share`、`player/presence`、`runtime_templates`，将 `daemon/auth` 收敛为单 Token 个人鉴权
- [ ] 移除 `sea-orm`、`sea-orm-migration`、`rusqlite`，建立 `sqlx`（SQLite WAL + FTS5）+ `sqlx::migrate!()` + Repository Trait 隔离层
- [ ] 将 `cli db query` 迁移至 `sqlx` 只读连接并保留测试覆盖
- [ ] 补强 `lofty 0.26.0` 内嵌标签、封面、LRC 歌词读写一等能力并补齐单测/集成测试
- [ ] `pnpm qa` 全部通过且无 `sea_orm` / `rusqlite` 残留
