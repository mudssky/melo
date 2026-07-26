# 播放核心稳定性

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

统一播放状态机：队列、自动切歌、进度同步、会话恢复、音量/循环/随机模式。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-10-melo-playback-queue-stability-design.md`
- `docs/superpowers/specs/2026-04-10-melo-playback-auto-advance-design.md`
- `docs/superpowers/specs/2026-04-10-melo-playback-progress-sync-design.md`
- `docs/superpowers/specs/2026-04-10-melo-playback-session-recovery-design.md`
- `docs/superpowers/specs/2026-04-10-melo-playback-volume-and-modes-design.md`

### Plans
- `docs/superpowers/plans/2026-04-10-melo-playback-queue-stability.md`
- `docs/superpowers/plans/2026-04-10-melo-playback-auto-advance.md`
- `docs/superpowers/plans/2026-04-10-melo-playback-progress-sync.md`
- `docs/superpowers/plans/2026-04-10-melo-playback-session-recovery.md`
- `docs/superpowers/plans/2026-04-10-melo-playback-volume-and-modes.md`


## 范围


- `PlayerService` 状态机与 queue 规则
- track-end 自动 advance
- position/progress 契约贯穿 HTTP/WS/CLI/TUI
- daemon 重启后会话恢复
- volume/mute/repeat/shuffle


## 验收 / 完成证据


- 代码：`src/domain/player/service*`、`src/core/model/player.rs`、`src/daemon/app.rs`（`restore_persisted_session`）
- 测试：`tests/player_service.rs`、`tests/player_session_recovery.rs`、`tests/api_server.rs`（auto advance / snapshot）
- 配置：`player.restore_last_session`


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
