# 播放后端 mpv/libmpv

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

mpv-ipc headless client mode，以及 libmpv 默认 + auto fallback 可见通知。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-13-melo-mpv-client-mode-and-libmpv-design.md`
- `docs/superpowers/specs/2026-04-13-melo-libmpv-default-auto-fallback-design.md`

### Plans
- `docs/superpowers/plans/2026-04-13-melo-mpv-ipc-client-mode-phase-1.md`
- `docs/superpowers/plans/2026-04-13-melo-libmpv-default-auto-fallback-phase-2.md`


## 范围


- mpv-ipc headless / stop reason / TUI 退出停播
- PlaybackSessionHandle 抽象
- libmpv 后端 + auto 回退链
- backend_notice 暴露到 status/TUI/CLI


## 验收 / 完成证据


- 代码：`src/domain/player/libmpv_backend.rs`、`src/domain/player/factory.rs`、`src/core/model/player.rs::backend_notice`
- 测试：`tests/cli_remote.rs`（backend_notice / libmpv healthy）、`tests/tui_app.rs`、`src/daemon/app/tests.rs`
- 提交：`feat(player): add libmpv backend with auto fallback`、`feat(tui): surface backend fallback notices` 等


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
