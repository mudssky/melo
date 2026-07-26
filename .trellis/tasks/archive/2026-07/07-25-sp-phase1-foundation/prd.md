# Phase1 基础与 Rebaseline

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

完成 Melo Phase1 骨架、SeaORM 收敛、元数据/播放/WS/TUI 基础与全局 CLI 开发工作流。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-09-melo-design.md`
- `docs/superpowers/specs/2026-04-10-melo-global-cli-dev-workflow-design.md`

### Plans
- `docs/superpowers/plans/2026-04-09-melo-phase-1.md`
- `docs/superpowers/plans/2026-04-10-melo-phase-1-rebaseline.md`
- `docs/superpowers/plans/2026-04-10-melo-global-cli-dev-workflow.md`


## 范围


- crate/CLI 骨架、SQLite→SeaORM、library scan + Lofty
- Rodio 后端与 player service 基础
- daemon HTTP/WS、TUI 客户端基础
- beets 迁移脚本、global `pnpm link` 开发工作流


## 验收 / 完成证据


- rebaseline plan 实现步骤基本全部勾选（仅残留历史 commit 文案项）
- 测试：`tests/db_bootstrap.rs`、`tests/seaorm_repository.rs`、`tests/lofty_reader.rs`、`tests/library_scan.rs`、`tests/player_service.rs`、`tests/api_server.rs`、`tests/cli_help.rs`
- 脚本：`package.json` 的 `link:dev` / `setup:dev`，`bin/melo-dev.cjs`，`scripts/beets_to_melo.py`


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
