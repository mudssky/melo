# 扫库与运行时任务进度 UI

## 状态
**planning · Wave1 · P2**

## 目标
长时间 scan/open 目录等任务在 Web（及必要时 TUI 已有则对齐）可见进度与失败，避免「点了没反应」。

## In scope
- 消费 runtime task / scan 进度 API 或 WS
- Web 顶栏或库页进度条/文案
- 失败可读

## Out of scope
- 任意任务编排引擎重写

## 验收
- [ ] 扫库过程有进度反馈
- [ ] 结束后自动消失或可dismiss
- [ ] 失败显示原因摘要
