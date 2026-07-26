# Superpowers 迁移到 Trellis

## 背景

`docs/superpowers/` 保存了 Melo 早期以 Superpowers 工作流产出的 design/plan 文档。
这些文档已驱动大量实现，但 checkbox 大多未回写，也无法被 Trellis 任务系统直接调度。

本父任务负责把历史能力拆成可追踪的 Trellis 子任务 + PRD，并按代码/测试/提交证据标记完成度。

## 目标

1. 将 `docs/superpowers/specs` 与 `plans` 按主题收敛为父子任务树
2. 每个子任务有独立 PRD（来源、范围、验收、状态）
3. 已落地能力标记 completed 并 archive
4. 未落地能力保留为 planning，可直接进入后续实现

## 非目标

- 不在本任务中重写业务代码
- 不删除 `docs/superpowers/` 历史文档（仅加状态戳）
- 不替代 `.trellis/spec/` 编码规范填充（仍由 `00-bootstrap-guidelines` 负责）

## 子任务地图

| 子任务 | 主题 | 状态判定 |
|---|---|---|
| `07-25-sp-phase1-foundation` | Phase1 / rebaseline / global CLI | completed |
| `07-25-sp-playback-core` | 播放队列/进度/会话/音量模式 | completed |
| `07-25-sp-daemon-ops` | daemon 运维/注册/DB/文档访问 | completed |
| `07-25-sp-api-envelope` | OpenAPI + 统一响应壳 | completed |
| `07-25-sp-direct-open` | 直开/临时歌单/后台扫描 | completed |
| `07-25-sp-logging` | 统一日志与 verbose 启动 | completed |
| `07-25-sp-tui-playlist-launch` | 歌单 TUI + 启动语义 | completed |
| `07-25-sp-player-backends` | mpv-ipc / libmpv fallback | completed |
| `07-25-sp-tui-runtime-ux` | 双模 runtime 与可用性修复 | completed |
| `07-25-sp-help-i18n` | Help 多语言 | **open / planning** |

## 判定方法

1. Superpowers plan 目标与 task 列表
2. `git log` 对应 feat/docs 提交
3. `tests/` 与 `src/` 中的契约与回归测试

## 验收标准

- [x] 父任务下存在完整子任务树
- [x] 每个子任务有 PRD
- [x] 已完成子任务 archive 后父任务进度正确反映
- [x] 未完成项（help-i18n）保留可执行 PRD
- [x] `docs/superpowers/plans/*` 盖上 Trellis 状态戳

## 来源

- `docs/superpowers/specs/`
- `docs/superpowers/plans/`
- 迁移日期：2026-07-25
