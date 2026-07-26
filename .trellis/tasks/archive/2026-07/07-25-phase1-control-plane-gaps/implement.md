# 控制面残留补齐 — 执行计划

## 检查清单

### Task 1: queue add + player seek
- [ ] `src/cli/args.rs` 加 `QueueCommand::Add`、`PlayerCommand::Seek`
- [ ] `src/cli/run.rs` 补对应 match 分支
- [ ] `src/api/player.rs` 加 `seek` handler + `SeekRequest`
- [ ] `src/domain/player/backend.rs` 确认/补 `PlaybackSessionHandle::seek`
- [ ] `src/daemon/server.rs` 加 `/api/player/seek` route
- [ ] `src/api/docs.rs` 追加
- [ ] `tests/api_seek.rs` + `tests/cli_control_plane.rs` 覆盖

### Task 2: config 子命令
- [ ] `src/cli/args.rs` 加 `ConfigCommand` enum，`Command::Config` 改 subcommand
- [ ] 新建 `src/cli/config/{mod.rs,run.rs}`
- [ ] `src/cli/run.rs` 补 `Command::Config { command }` 分支
- [ ] `src/api/system.rs` 加 `config` handler
- [ ] `src/daemon/server.rs` 加 `/api/system/config` route
- [ ] `tests/cli_control_plane.rs` 覆盖 show/validate（edit 做冒烟）

### Task 3: db init/migrate/doctor
- [ ] `src/cli/run.rs` 补 `DbCommand::Init/Migrate/Doctor` 分支（调 `core::db::bootstrap` / `migrator`）
- [ ] `tests/cli_control_plane.rs` 覆盖

### Task 4: 收尾
- [ ] `pnpm qa` 通过
- [ ] OpenApi 含 seek + system/config
- [ ] 无 unreachable panic

## 验证命令

```bash
cargo test --test api_seek
cargo test --test cli_control_plane
cargo check
pnpm qa
```

## 风险点

- `PlaybackSessionHandle::seek` 若 trait 未定义，需补方法并让所有 backend 实现
- `ConfigCommand::Edit` 在无 TTY 环境应优雅降级（打印路径而非卡死）
- `DbCommand::Doctor` 与 `daemon doctor` 语义区分：前者查 DB 文件，后者查进程
