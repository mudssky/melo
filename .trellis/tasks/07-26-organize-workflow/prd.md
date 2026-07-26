# Organize 日常工作流可用化

## 状态
**planning · Wave2 · P2**

## 目标
organize 形成 preview→确认→apply 闭环（CLI/HTTP 为主），失败可解释，文档可跟做。

## In scope
- 审计并补齐 `organize/preview` 与 `organize/apply` 及 CLI UX
- dry-run 与执行差异、确认旗标、失败报告
- 危险提示文档；边角测试
- 可选 Web 只读预览

## Out of scope
- 自动定时整理
- 复杂 GUI 规则编辑器
- beets 100% 兼容

## 验收
- [ ] 文档一条龙可跟做
- [ ] apply 前必须 preview 或显式确认策略写清
- [ ] 失败有文件级原因或等价明确语义
- [ ] 相关测试通过
