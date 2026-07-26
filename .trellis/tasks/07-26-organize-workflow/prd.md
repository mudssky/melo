# Organize 日常工作流可用化

## 状态
**planning · Wave2 · P2**

## 目标
让 organize 从「能 preview 统计」变成日常可用的 preview→确认→apply 闭环（CLI 为主，Web 可只读预览或简单触发）。

## In scope
- 核对现有 preview/apply API/CLI
- 清晰 dry-run 与执行差异、回滚/失败报告
- 文档示例与危险提示
- 补测试边角

## Out of scope
- 自动定时整理
- GUI 复杂规则编辑器（可极简）

## 验收
- [ ] 文档一条龙可跟做
- [ ] apply 前必须 preview 或显式 --force 策略写清
- [ ] 失败有文件级原因
