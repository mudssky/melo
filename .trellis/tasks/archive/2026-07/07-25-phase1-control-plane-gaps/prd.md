# 控制面残留补齐

## 背景与目标

一期设计 §3.3 / §10.1 / §10.2 中，以下控制面入口 **缺失或残缺**：

- `melo queue add <song-id...>` — `QueueCommand` 缺 `Add`（只有 Show/Remove/Move/Clear/Play）
- `melo config show/edit/validate` — `Command::Config` 是裸命令，无子命令
- `melo db init/migrate/doctor` — `DbCommand` 有定义但 `run.rs` 只处理 Path/Vacuum/Backup
- `melo player seek <target>` — `PlayerCommand` 无 Seek
- `POST /api/player/seek` — 缺
- `GET /api/system/config` — 缺（只有 health/status/shutdown）

## 现状证据

- `src/cli/args.rs:1029` — `QueueCommand` 无 `Add`
- `src/cli/args.rs:204` — `Command::Config` 裸 variant
- `src/cli/args.rs:210` — `DbCommand` 有 Init/Migrate/Doctor 定义
- `src/cli/run.rs:379-392` — `DbCommand` 只匹配 Path/Vacuum/Backup，Init/Migrate/Doctor 落入 unreachable
- `src/cli/args.rs:1850` — `PlayerCommand` 无 Seek
- `src/daemon/server.rs:65-80` — 无 `/api/player/seek`
- `src/api/system.rs` — 无 `config` handler（只有 health/status/shutdown）

## 范围

### In scope

#### CLI

```bash
melo queue add <song-id...>             # 追加到队尾
melo config show                        # 打印生效配置（脱敏）
melo config edit                        # 打开编辑器（$EDITOR 或默认）
melo config validate                    # 校验配置文件
melo db init                            # 显式建库
melo db migrate                         # 显式跑 migration
melo db doctor                          # 健康检查
melo player seek <target>               # 目标秒数或 +-5s / +1m
```

#### HTTP

- `POST /api/player/seek` — body: `{ "target": "+5s" | "30" | "-10s" }`
- `GET /api/system/config` — 返回脱敏后的生效配置（隐藏 secret 字段）

### Out of scope

- 不做 `melo db reset`（一期 §4 明确不做）
- 不做 `melo db query`（一期 §4 明确不做）
- 不改 `PlayerSnapshot` 结构
- 不改配置文件 schema

## 验收标准

- [ ] `melo queue add 1 2 3` 能追加到 daemon queue
- [ ] `melo config show/validate` 输出正确，`edit` 能调起编辑器
- [ ] `melo db init/migrate/doctor` 不再 unreachable，行为正确
- [ ] `melo player seek 30` / `+5s` / `-10s` 能调整播放位置
- [ ] `POST /api/player/seek` 返回 `ApiResponse<PlayerSnapshot>`
- [ ] `GET /api/system/config` 不泄漏 secret（如未来 token 字段）
- [ ] `tests/cli_control_plane.rs` 覆盖 queue add / config / db / seek
- [ ] `tests/api_seek.rs` 覆盖 seek handler
- [ ] `pnpm qa` 通过

## 并行边界

- **own**: `src/cli/config/`（新建）、`src/api/system.rs::config`、`src/api/player.rs::seek`、`tests/cli_control_plane.rs`、`tests/api_seek.rs`
- **own（区块）**: `src/cli/args.rs` 的 `QueueCommand::Add` / `ConfigCommand` / `PlayerCommand::Seek` / `DbCommand` 分支、`src/cli/run.rs` 的对应 match 分支、`src/daemon/server.rs` 的 `/api/player/seek` + `/api/system/config` route、`src/api/docs.rs`
- **read_only**: `src/domain/player/*`（seek 调 session handle）、`src/core/config/settings.rs`

## 并行性

本任务与 `library-surface` / `playlist-surface` **完全独立**，可同批启动。
`args.rs` 接触的 enum 区块不重叠（Config/Queue::Add/Player::Seek vs Library/Playlist）。

## 来源

- 一期设计：§3.3（CLI 面）、§4（db 职责）、§10.1（system API）、§10.2（player API）
- 父任务：`07-25-melo-phase1-design-gaps`
- 迁移日期：2026-07-25
