# CLI 异步任务 wait/show

## 状态
**planning · Wave A2 · P2**

## 目标
让 Agent 在 `library scan` 等长任务后能 **查询/等待** runtime task，替代盲 sleep。

## In scope
- 调研现有 task API/模型（OpenAPI RuntimeTask 等）
- CLI：`tasks list|show|wait`（名称可调）
- wait：轮询或阻塞至 terminal 状态，超时参数
- JSON 输出 + 非 0 当失败态
- 与 Web `library-task-progress-ui` 共享后端，不重复造 store

## Out of scope
- 漂亮 TUI 进度条（可选 human）
- 重做任务系统

## 依赖
- A0 契约
- 后端 task 查询能力（不足则本任务最小补 API 并登记 OpenAPI）

## 验收
- [ ] 可 show 活跃/最近 task JSON
- [ ] wait 在完成时 exit 0，失败 exit≠0
- [ ] 超时行为有文档与测
