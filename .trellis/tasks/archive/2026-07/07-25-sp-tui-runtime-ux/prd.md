# TUI 双模播放与可用性修复

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

轻量 playback runtime + 缓存乐观 TUI，并修复切歌/时间/歌词/封面/预览刷新等可用性缺陷。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-14-melo-tui-dual-mode-playback-and-usability-design.md`
- `docs/superpowers/specs/2026-04-14-melo-tui-playback-usability-fixes-design.md`

### Plans
- `docs/superpowers/plans/2026-04-14-melo-tui-dual-mode-playback-and-usability.md`
- `docs/superpowers/plans/2026-04-14-melo-tui-playback-usability-fixes.md`


## 范围


- playback runtime stream 与 content API
- TUI cache + reconciliation
- 本地时钟/歌词跟随/封面来源稳定性
- verbose 不污染 alternate screen


## 验收 / 完成证据


- 提交：`feat(player): add lightweight playback runtime stream`、`feat(tui): add cached runtime state and reconciliation flow`、`feat(tui): 实现Melo TUI播放可用性修复计划`
- 模型：`playback mode` / track content snapshots


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
