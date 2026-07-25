# TUI 歌单与启动语义

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

歌单优先 TUI 主页、当前播放上下文，以及可用的启动/焦点/鼠标/keymap 语义。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-12-melo-playlist-view-and-current-play-context-design.md`
- `docs/superpowers/specs/2026-04-12-melo-tui-usability-and-launch-semantics-design.md`

### Plans
- `docs/superpowers/plans/2026-04-12-melo-playlist-view-and-current-play-context.md`
- `docs/superpowers/plans/2026-04-12-melo-tui-usability-and-launch-semantics.md`


## 范围


- playlist browser home / preview / play
- current play context 可见
- bare `melo` 启动语义、caller cwd
- action-driven keymap、mouse、focus highlight


## 验收 / 完成证据


- 测试：`tests/tui_home.rs`、`tests/tui_app.rs`
- 提交：`feat: add playlist-first tui home flow`、`feat(cli): preserve caller cwd and bare launch semantics`、`feat(tui): add configurable action-driven keymap` 等


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
