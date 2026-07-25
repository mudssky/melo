# 一期设计缺口收敛

## 背景与目标

对照 `docs/superpowers/specs/2026-04-09-melo-design.md`（Melo 一期设计），
盘点当前代码已落地能力，收敛尚未形成 Trellis 任务的残余缺口。

一期设计 §14.1「必须完成」清单中，以下能力 **没有对应 Trellis 任务**，
且部分连 API/CLI 入口都缺失：

- `melo library` 子命令面（scan/list/search/show/stats/organize）与 `/api/library/*`
- `melo playlist` 静态歌单 CRUD / load / sync 与 `/api/playlists/*` CRUD
- `melo queue add`、`melo config show/edit/validate`、`melo db init/migrate/doctor`、`melo player seek`
- `/api/system/config`、`POST /api/player/seek`
- TUI 多视图（Songs/Artists/Albums/Search/Settings）

本父任务只负责**任务地图与跨子任务契约**，不直接实现。

## 子任务地图

| 子任务 | 范围 | own_files（独占） | 可并行 |
|---|---|---|---|
| `07-25-phase1-library-surface` | library CLI+API | `src/api/library*`、`src/cli/library*`、`tests/library_*.rs` | 与 playlist/control/tui 并行 |
| `07-25-phase1-playlist-surface` | playlist CLI+API | `src/api/playlist.rs` 扩展、`src/cli/playlist*`、`tests/playlist_*.rs` | 与 library/control/tui 并行 |
| `07-25-phase1-control-plane-gaps` | queue/config/db/seek+API | `src/api/system.rs`、`src/api/player.rs::seek`、`src/cli/config*`、`tests/cli_*.rs` | 与 library/playlist/tui 并行 |
| `07-25-phase1-tui-multi-view` | TUI 视图 | `src/tui/view/*`、`src/tui/app/view_*.rs`、`tests/tui_*.rs` | 与后端三组并行 |

## 跨子任务契约（并行安全的关键）

### 共享文件写入约定

下列文件会被多个子任务触碰，约定 **按块标注**，避免冲突：

1. `src/cli/args.rs`
   - `Command::Library` → 子命令化：`library-surface` 拥有 `LibraryCommand` enum 定义
   - `Command::Playlist` → 扩展 `PlaylistCommand`：`playlist-surface` 拥有
   - `Command::Config` → 子命令化：`control-plane-gaps` 拥有 `ConfigCommand` enum
   - `Command::Queue` → 补 `Add`：`control-plane-gaps` 拥有 `QueueCommand::Add`
   - `PlayerCommand` → 补 `Seek`：`control-plane-gaps` 拥有
   - **规则**：每个子任务只改自己拥有的 enum variant 区块，PR 合并时按文件级 rebase

2. `src/daemon/server.rs::router`
   - 路由按 `/api/library/*`、`/api/playlists/*`、`/api/system/config`、`/api/player/seek`
     前缀分组，各子任务在自己前缀下追加 `.route(...)`，互不重叠

3. `src/api/docs.rs`（OpenApi 声明）
   - 各子任务追加自己的 `#[utoipa::path]` paths，不改他人条目

4. `src/lib.rs` / 模块声明
   - 新增模块文件由 own_files 所有者声明，避免双声明

### 并行执行模型

- 4 个子任务可 **同时 in_progress**，每个开独立 worktree（`~/.worktrees/phase1-<slug>`）
- 合并顺序建议：library → playlist → control-plane → tui（后端先于前端）
- 每个子任务 PR 必须 **独立通过 `pnpm qa`**，不依赖未合并的他任务

## 非目标

- 不重写已落地能力（playback/daemon/direct-open 已 archive）
- 不做 Web 前端（一期 §14.2 明确不做）
- 不做 auto-tag / MusicBrainz（一期 §14.2 明确不做）
- 不做 help-i18n（已有独立任务 `07-25-sp-help-i18n`）

## 验收标准

- [ ] 每个子任务有 prd.md / design.md / implement.md
- [ ] 共享文件写入边界在本父 PRD 中明确
- [ ] 子任务可独立 start 且 `pnpm qa` 通过
- [ ] 一期设计 §14.1 清单项有对应 Trellis 任务覆盖

## 来源

- `docs/superpowers/specs/2026-04-09-melo-design.md`（一期设计正文）
- 代码现状：`src/cli/args.rs`、`src/daemon/server.rs`、`src/api/`、`src/domain/`
- 迁移日期：2026-07-25
