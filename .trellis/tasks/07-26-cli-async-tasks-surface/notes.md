# Notes · cli-async-tasks-surface

## 交付
- `GET /api/tasks/current` → `{ task: RuntimeTaskSnapshot | null }`（同源 `RuntimeTaskStore`）
- CLI：`melo tasks show` / `melo tasks wait [--timeout-ms] [--interval-ms] [--task-id]`
- wait 默认：**空闲即成功** `reason=idle`；`Failed` exit 1；超时 exit 1 + message 含 timeout
- catalog：`tasks.show` / `tasks.wait`（`starts_server_audio=false`，wait side_effects 含 polling）
- OpenAPI 已登记并 `pnpm docs:api:check`

## 验证
```bash
cargo test -q --lib tasks_wait
cargo test -q --test cli_tasks
cargo test -q --test cli_help
pnpm docs:api:check
```

## 默认行为（文档）
- `tasks wait` 在 current 已为 None 时 **立即 exit 0**（`reason=idle`），避免 scan 结束后 Agent 盲等。
- 若需等待特定任务，传 `--task-id`；与当前活动任务不一致 → exit 1。
