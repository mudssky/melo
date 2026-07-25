# 统一日志与 verbose 启动

## 状态

**completed**（历史 Superpowers 能力已在代码中落地，本任务仅做 Trellis 归档）

迁移日期：2026-07-25

## 目标

CLI/daemon 统一日志体系；`melo --verbose` 暴露启动链与 daemon 日志。

## 来源


### Specs
- `docs/superpowers/specs/2026-04-12-melo-startup-verbose-and-unified-logging-design.md`

### Plans
- `docs/superpowers/plans/2026-04-12-melo-startup-verbose-and-unified-logging.md`


## 范围


- logging config / global flags
- pretty terminal + file logging
- verbose 启动阶段输出


## 验收 / 完成证据


- 代码：`src/core/config/settings.rs` 日志相关配置
- 提交：`feat(logging): 添加日志配置选项并集成serde支持`
- 设计/计划文档已落地并有后续 TUI verbose boundary 联动


## 验收清单

- [x] 设计目标已在当前代码库中具备对应实现或回归测试
- [x] Superpowers 源文档已记录到本 PRD
- [x] 任务已 archive 为 completed
