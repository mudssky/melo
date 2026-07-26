# Playlist 管理面补齐 — 执行计划

## 检查清单

### Task 1: domain 层补全
- [ ] `repository.rs` 加 `delete_static / rename_static / remove_songs`
- [ ] `service.rs` 加 `delete / rename / remove_songs / load_to_queue`
- [ ] `tests/playlist_service.rs` 扩展覆盖 delete/rename/remove/load

### Task 2: HTTP 面
- [ ] `src/api/playlist.rs` 加 list/show/create/delete/rename/add/remove/load/sync
- [ ] 全部 `#[utoipa::path]` + `ApiResponse<T>`
- [ ] `src/api/docs.rs` 追加 paths
- [ ] `src/daemon/server.rs` 追加 `/api/playlists/*` route
- [ ] `tests/playlist_api.rs` 覆盖全 CRUD

### Task 3: CLI 面
- [ ] `src/cli/args.rs` 扩展 `PlaylistCommand`
- [ ] 新建 `src/cli/playlist/{mod.rs,run.rs}`
- [ ] `src/cli/run.rs` 增 `Command::Playlist { command }` 全分支
- [ ] `tests/cli_playlist.rs` 覆盖映射

### Task 4: 收尾
- [ ] `pnpm qa` 通过
- [ ] OpenApi 含全部 playlists 路径
- [ ] smart 歌单 list/show 正确标记 kind

## 验证命令

```bash
cargo test --test playlist_service
cargo test --test playlist_api
cargo test --test cli_playlist
pnpm qa
```

## 风险点

- `rename` 冲突检查必须先查重，避免唯一约束 panic
- `load --replace` 必须原子（clear + insert 在同一事务或 service 锁内）
- smart 歌单 `sync` 一期可设计为 no-op（配置驱动，无缓存），但 CLI 要提示
