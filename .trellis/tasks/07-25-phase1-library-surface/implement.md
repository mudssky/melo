# Library 管理面补齐 — 执行计划

## 检查清单

### Task 1: HTTP 面（api 层）
- [ ] 新建 `src/api/library.rs`，实现 scan/list/songs/:id/artists/albums/search/stats
- [ ] 实现 organize/preview、organize/apply、songs/:id/lyrics、artwork/:owner_kind/:owner_id
- [ ] 所有 handler 加 `#[utoipa::path]` 并返回 `ApiResponse<T>`
- [ ] `src/api/mod.rs` 声明 `pub mod library;`
- [ ] `src/api/docs.rs` 追加 library paths
- [ ] `src/daemon/server.rs` 追加 `/api/library/*` route 块
- [ ] `tests/library_api.rs` 覆盖全部 handler

### Task 2: CLI 面
- [ ] `src/cli/args.rs` 新增 `LibraryCommand` enum，`Command::Library` 改为 subcommand
- [ ] 新建 `src/cli/library/{mod.rs,run.rs}`，分发到 HttpClient
- [ ] `src/cli/run.rs` 增加 `Command::Library { command }` 分支
- [ ] `src/cli/mod.rs` 声明 `pub mod library;`
- [ ] `tests/cli_library.rs` 覆盖 scan/list/search/show/stats/organize

### Task 3: 收尾
- [ ] `pnpm qa` 通过
- [ ] OpenApi `/api/openapi.json` 含全部 library 路径
- [ ] 更新 `src/cli/args.rs` 的 `Library` about 文案

## 验证命令

```bash
cargo test --test library_api
cargo test --test cli_library
cargo test --test library_scan      # 回归 domain
cargo test --test library_search    # 回归 domain
cargo test --test organize_rules    # 回归 domain
pnpm qa
```

## 风险点

- `Command::Library` 改 subcommand 是破坏性变更：确认无脚本依赖旧裸命令
- artwork owner_kind（album/song）路由参数需与 `artwork_refs.owner_kind` 枚举一致
