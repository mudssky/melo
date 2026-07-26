# 实施：扫库与运行时任务进度 UI

## 依赖
- `GET /api/tasks/current` 已存在；TUI WS 可选推送。

## 步骤
1. [x] 读 RuntimeTaskSnapshot 字段
2. [x] Web：`api/tasks.ts` 轮询 + 可选 `/api/ws/tui` 写缓存
3. [x] `TaskProgressBanner` + View；挂 `AppShell`
4. [x] 完成 4s 自动 dismiss；Failed 可关闭
5. [x] 测试 helpers + 各 phase 渲染
6. [ ] 手动扫库（可选）

## 验证
```bash
pnpm --filter @melo/web exec vitest run src/features/library/taskProgress.test.tsx
# 6 passed；AppShell 仍绿
```

## 完成定义
- [x] phase/计数反馈
- [x] 结束可消失/dismiss
- [x] 失败显示 last_error
- [x] 不 invalidate library 列表
- [x] 测试覆盖
