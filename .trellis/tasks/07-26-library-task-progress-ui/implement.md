# 实施：扫库与运行时任务进度 UI

## 依赖
- 后端已有：`RuntimeTaskStore`、`RuntimeTaskSnapshot`、TUI/`/api/ws/tui` 推送。
- 前端：`AppShell`、`LibraryLayout`、WS 客户端模式（可参考 `apps/web/src/api/ws.ts`）。
- 并行友好：`ws-client-library-refresh`（列表刷新）；本任务不阻塞对方。
- 出声语义无关。

## 步骤
1. 读 `src/core/model/runtime_task.rs`、`src/daemon/tasks.rs`、`src/api/ws.rs` 的 tui 流，确认 JSON 字段名（snake_case）。
2. 决定 Web 数据入口：
   - A：`connect` `/api/ws/tui` 解析 `active_task`；或
   - B：新增 `GET /api/system/tasks/active` 包装 `runtime_tasks().current()` + 短轮询。
   默认试 A；若类型噪音大则 B（须 `docs.rs` + OpenAPI）。
3. 新增 `apps/web/src/features/library/TaskProgressBanner.tsx`（或 `components/`）：展示 phase 进度条/文案、错误、dismiss。
4. 挂到 `AppShell` 或 `LibraryLayout`；store 可用轻量 zustand 或组件内 state。
5. 单测：mock snapshot 各 phase；Failed 展示 error；Completed 可 dismiss。
6. 手动：触发 `POST /api/library/scan` 或 open 目录，观察 banner → 完成后列表仍由 refresh 任务更新。

## 主要文件
| 路径 | 动作 |
|---|---|
| `apps/web/src/features/library/TaskProgressBanner.tsx` | 新增 |
| `apps/web/src/app/AppShell.tsx` 或 `LibraryLayout.tsx` | 挂载 |
| `apps/web/src/api/ws.ts` 或 `api/system.ts` | 订阅/拉取 |
| `apps/web/src/api/types.ts` | RuntimeTask 类型 |
| `src/api/system.rs` / `docs.rs` | 仅当选 B |
| `src/core/model/runtime_task.rs` | 只读参考 |
| `src/daemon/tasks.rs` | 只读参考 |

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/library
# 若新增 REST：
pnpm docs:api:check
cargo test --lib daemon::tasks::
```
手动扫一个中等目录，确认 progress 数字变化与失败态。

## 风险
- 误在每个 index tick invalidate React Query → 卡死；进度与 refresh 严格分通道。
- 回滚：卸 banner 与订阅即可。

## 完成定义
- [ ] 扫库过程有 phase/计数反馈
- [ ] 结束自动消失或可 dismiss
- [ ] 失败显示原因摘要
- [ ] 不引入列表轮询风暴
- [ ] 测试覆盖 phase 渲染
