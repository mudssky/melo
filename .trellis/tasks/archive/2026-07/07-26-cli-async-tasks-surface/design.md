# 设计：CLI 异步任务 wait/show

## 1. 目标与边界

- **做**：Agent 在 `library scan` 等长任务后可 **查询/等待** runtime task，替代盲 `sleep`。
- **不做**：重做任务系统；TUI 进度条美化；多任务调度器产品化。
- **现状锚点**：
  - 模型：`RuntimeTaskSnapshot` / `RuntimeTaskPhase`（`src/core/model/runtime_task.rs`）
  - 存储：`RuntimeTaskStore`（`src/daemon/tasks.rs`）— `current()` + watch
  - 暴露：嵌在 `TuiSnapshot.active_task` 与 `/api/ws/tui`；**尚无**独立 REST `GET /api/tasks*`
  - Web 进度 UI 任务将共享同一 store——本任务可最小补 HTTP，禁止第二 store

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 数据源 | 复用 `RuntimeTaskStore` | 与 TUI/Web 同源 |
| HTTP | 最小 `GET /api/tasks/current`（或 `/api/runtime-tasks/current`）返回 `Option<RuntimeTaskSnapshot>` | CLI/MCP 不靠解析整包 TUI |
| 可选 list | 一期仅 current；历史 list **非目标**（store 现为单槽） | YAGNI |
| wait 策略 | CLI 侧 poll `current` + interval/timeout；完成态看 phase | 不强制新 WS；events-watch 可后优 |
| 终端态 | `Completed` → exit 0；`Failed` → exit 1 + envelope；超时 → exit 1，`code=timeout` 或 `internal`+hint | 与父契约一致 |
| 无任务 | show 输出 `null`/`{task:null}` ok；wait 无任务且 `--require-task` 则失败，默认「已空闲」exit 0 需写清 | implement 锁定默认：**空闲视为成功**（scan 已结束） |

## 3. 数据 / API

### 3.1 REST（本任务可加，登记 OpenAPI）

```text
GET /api/tasks/current
→ ApiResponse<Option<RuntimeTaskSnapshot>>
```

- 路由：`src/api/` 新小模块或挂 `library` 旁；`daemon/server.rs` 注册
- `docs.rs`：本任务 path 块；与 Web api-contract-ci **错峰**，Web 优先合并冲突

### 3.2 CLI

```text
melo tasks show              # 当前 task JSON
melo tasks wait [--timeout-ms N] [--interval-ms N] [--task-id ID]
```

- `wait`：轮询 until phase ∈ {Completed, Failed} 或 current 变为 None（成功结束清槽）或 timeout
- 若指定 `task_id` 与 current 不符：继续等或报错——**一期**：id 不匹配且 current 为其它任务 → exit 1 `code=api_error` message 说明

### 3.3 成功 / 失败 envelope

- show 成功：`{ "ok": true, "task": null | RuntimeTaskSnapshot }`
- wait 成功：最后一次 snapshot 或 `{ "ok": true, "task": null, "reason": "idle" }`
- wait 失败：Failed phase → `ok:false`，message=last_error；exit 1
- timeout：exit 1，hint 建议加大 timeout 或改 watch

### 3.4 出声

| 动作 | 改 queue | 改 current | 出声 |
|---|---|---|---|
| tasks show/wait | 否 | 否 | 否 |

## 4. 文件归属

| 路径 | 职责 |
|---|---|
| `src/api/tasks.rs`（新建）或等价 | GET current handler |
| `src/daemon/server.rs` | 挂路由 |
| `src/api/docs.rs` | 登记 path（块级） |
| `src/api/mod.rs` | mod |
| `src/cli/client.rs` | `tasks_current()` |
| `src/cli/args.rs` | `Command::Tasks { Show \| Wait {..} }` |
| `src/cli/run.rs` | show + wait 循环 |
| `src/cli/tools_catalog.rs` | 条目 |
| `tests/cli_remote.rs` 或 `tests/cli_tasks.rs` | show/wait/timeout |
| 与 Web `library-task-progress-ui` | 共享 DTO；协商 path 名一次 |

## 5. 边界与风险

| 风险 | 缓解 |
|---|---|
| 双改 docs.rs | 父 implement 守卫；小 diff |
| wait 忙等 | 默认 interval 200–500ms；上限 timeout |
| 与 events-watch 重复 | wait 用 HTTP poll；流式优选用 watch 任务 |
| store 无历史 | PRD 已声明 list 非目标 |

## 6. 非目标

- 取消任务 API
- 多 concurrent task 队列
- skill 内 sleep 配方（禁止作为唯一策略）

## 7. 验证思路

- 单测 handler：store start_scan → GET 非空 → complete → null/Completed
- CLI：mock 或短 scan → wait exit 0
- timeout 极短 → 非 0
