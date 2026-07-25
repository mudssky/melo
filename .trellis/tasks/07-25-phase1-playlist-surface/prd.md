# Playlist 管理面补齐

## 背景与目标

一期设计 §7 / §10.5 / §9.4 要求 static + smart 歌单统一面。
当前 `PlaylistCommand` 只有 `Promote` / `Cleanup`（ephemeral 维护），
**缺 create/delete/rename/add/remove/load/list/show/sync**。
`/api/playlists/*` 只有 `preview` / `play` / `play-command`，**缺 CRUD/load/sync**。

domain 层 `PlaylistService` 已有 `create_static / add_songs / list_all / preview / queue_items`，
repository 已有 `create_static / add_songs / list_static / list_visible`，缺 delete/rename/remove。

## 现状证据

- `src/cli/args.rs:123` — `PlaylistCommand` 只有 Promote/Cleanup
- `src/daemon/server.rs:107-118` — 只有 `/api/playlists/preview|play|play-command`
- `src/domain/playlist/service.rs:60` — 有 `create_static`、`add_songs`，无 delete/rename/remove
- `src/domain/playlist/repository.rs:71` — 有 `create_static`、`add_songs`、`list_static`，无 delete/rename/remove_songs
- `tests/playlist_service.rs` — 已测 static+smart 合并视图，未测 CRUD 全链路

## 范围

### In scope

#### CLI（扩展 `PlaylistCommand`）

```bash
melo playlist list                       # static + smart + visible ephemeral
melo playlist show <name>                # 详情 + 预览前 N 首
melo playlist create <name> [--desc ...]
melo playlist delete <name>
melo playlist rename <old> <new>
melo playlist add <name> <song-id...>
melo playlist remove <name> <song-id...>
melo playlist load <name> [--append|--replace] [--play]
melo playlist preview <name>
melo playlist sync [name]               # smart 重新解析（一期可 no-op 或刷新缓存）
melo playlist promote <source-key> <new-name>   # 已有
melo playlist cleanup [--expired]        # 已有
```

#### HTTP（扩展 `src/api/playlist.rs`，对齐 §10.5）

- `GET /api/playlists`（已隐含于 tui/home，补独立端点）
- `GET /api/playlists/:name`
- `POST /api/playlists`（create）
- `DELETE /api/playlists/:name`
- `POST /api/playlists/:name/rename`
- `POST /api/playlists/:name/add`
- `POST /api/playlists/:name/remove`
- `POST /api/playlists/:name/load`（`?mode=append|replace&play=true`）
- `POST /api/playlists/sync`
- 保留已有 `preview` / `play` / `play-command`

### Out of scope

- 不改 smart playlist 配置文件格式（一期 §7.2 定义源在配置）
- 不做歌单导入/导出（一期未要求）
- 不改 ephemeral 已有逻辑

## 验收标准

- [ ] `melo playlist create/delete/rename/add/remove/load/list/show/sync` 全部可用
- [ ] static + smart 在 `list/show` 中统一视图（name/kind/count）
- [ ] `load --play` 能把歌单载入 queue 并触发播放
- [ ] 所有新增 `/api/playlists/*` 返回 `ApiResponse<T>` 并登记 OpenApi
- [ ] `tests/playlist_api.rs` 覆盖 CRUD/load/sync
- [ ] `tests/cli_playlist.rs` 覆盖 CLI 映射
- [ ] `pnpm qa` 通过

## 并行边界

- **own**: `src/api/playlist.rs`（扩展）、`src/cli/playlist/`（新建分发）、`src/domain/playlist/service.rs`（补 delete/rename/remove）、`src/domain/playlist/repository.rs`（补方法）、`tests/playlist_api.rs`、`tests/cli_playlist.rs`
- **own（区块）**: `src/cli/args.rs::PlaylistCommand`、`src/daemon/server.rs` 的 `/api/playlists/*` route 块
- **read_only**: `src/core/model/playlist.rs`、`src/api/queue.rs`（load 调 queue.add）

## 依赖

- 依赖 `phase1-library-surface` 的 `GET /api/library/songs/:id`（show 需要歌曲详情）
- 若并行开发，CLI `show` 可先 mock song 详情，合并后接真实 API

## 来源

- 一期设计：§7（歌单模型）、§10.5（playlists API）、§9.4（playlist 模块职责）
- 父任务：`07-25-melo-phase1-design-gaps`
- 迁移日期：2026-07-25
