# 扫库与运行时任务进度 UI

## 状态
**planning · Wave1 · P2**

## 目标
扫库/open 等长时间任务在 Web 可见进度与失败，避免「点了没反应」。

## In scope
- 消费 `RuntimeTaskSnapshot`（HTTP 与/或 `/api/ws/tui`）
- Web 顶栏/库页 banner：phase、计数、当前项、错误
- 完成可自动消失或 dismiss

## Out of scope
- 任务编排引擎重写、取消 API（若无则不做）
- 用列表轮询冒充进度
- 强制改 TUI（仅可对齐文案）

## 验收
- [ ] 扫库过程有进度反馈
- [ ] 结束后自动消失或可 dismiss
- [ ] 失败显示原因摘要
- [ ] 与列表 refresh 通道分离
