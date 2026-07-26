# 实施：CLI 异步任务 wait/show

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| `07-26-cli-machine-contract` | 硬 | emit/exit |
| `RuntimeTaskStore` / 模型 | 已有 | `src/daemon/tasks.rs`、`runtime_task.rs` |
| Web library-task-progress-ui | 协商 | 同 DTO；HTTP path 本任务可先加 |
| `07-26-cli-events-watch` | 并行 | 文件冲突低；wait 不依赖 WS |
| tools-catalog | 软 | 补 tasks.* 行 |

## 步骤

1. **盘点确认**  
   读 `RuntimeTaskStore::current/subscribe`、scan 完成如何清槽（TTL Completed/Failed）——wait 条件与 TTL 对齐（完成态可能短暂可见后变 None）。
2. **最小 API**  
   - 新建 `src/api/tasks.rs`：`current(State) -> Json<ApiResponse<Option<RuntimeTaskSnapshot>>>`  
   - `server.rs`：`.route("/api/tasks/current", get(...))`  
   - `docs.rs`：utoipa path 登记  
   - 若 Web 已占 path，改用其最终名并改 client。
3. **ApiClient**  
   `tasks_current(&self) -> MeloResult<Option<RuntimeTaskSnapshot>>`。
4. **CLI args**  
   ```text
   Tasks:
     Show
     Wait { timeout_ms: u64=120000, interval_ms: u64=300, task_id: Option<String> }
   ```
5. **run：show**  
   observe 只读 → emit task 字段。
6. **run：wait 循环**  
   - 记录开始 Instant  
   - loop：fetch current → 若 Failed → emit_error exit 1  
   - 若 Completed 或（None 且曾见过该 task/或默认 idle success）→ emit_success exit 0  
   - 若 elapsed > timeout → emit_error code 合适 exit 1  
   - sleep interval  
   - **锁定默认**：启动时已是 None → 立即成功（reason=idle），避免 Agent 卡死；若需强制存在任务加 `--require-active`（可选一期）。
7. **catalog**  
   `tasks.show` / `tasks.wait`：needs_daemon=true，starts_server_audio=false，side_effects 含 polling。
8. **测试**  
   - 单元：phase 判定纯函数（可抽 `task_wait_outcome`）  
   - 集成 `tests/cli_tasks.rs` 或扩 remote：注入 store 或打 scan 短路径  
   - timeout：interval 小、timeout 极小  
9. **OpenAPI check**（若改 API）  
   `pnpm docs:api:check`  
10. **skill 预留**  
    不写 skill 正文（A3）；确保命令名稳定。

## 文件列表

| 文件 | 操作 |
|---|---|
| `src/api/tasks.rs` | 新建 |
| `src/api/mod.rs` | mod |
| `src/daemon/server.rs` | 路由 |
| `src/api/docs.rs` | 登记 |
| `src/cli/client.rs` | 方法 |
| `src/cli/args.rs` | Tasks 块 |
| `src/cli/run.rs` | show/wait |
| `src/cli/tools_catalog.rs` | 行 |
| `tests/cli_tasks.rs` 或 `tests/cli_remote.rs` | 测 |
| 可选 `src/cli/tasks_wait.rs` | 抽出 wait 逻辑便于单测 |

**禁止**：新 RuntimeTaskStore；改 scan 业务核心（除非 API 缺口）。

## 验证命令

```bash
cargo test -q --test cli_remote
cargo test -q --test cli_tasks    # 若新建
pnpm docs:api:check               # 仅当改了 OpenAPI
# 手工：
# melo library scan <path> &
# melo tasks show --format json
# melo tasks wait --timeout-ms 60000 --format json
```

跳过全仓 test。

## 完成定义（DoD）

- [ ] GET current 可用且 OpenAPI 已登记（若本任务加 API）
- [ ] `tasks show` JSON 可 jq
- [ ] `tasks wait`：完成 exit 0；Failed exit 1；超时非 0 且有测
- [ ] 空闲默认行为有文档（implement/PR 说明）
- [ ] catalog 字段正确
- [ ] 与 Web 进度 UI 无第二套 task 模型

## 回滚

撤路由 + CLI；store 原样。注意 Web 若已依赖 path 需协调。

## 并行

- 与 events-watch：可同时；wait 不引入 WS 依赖
- 与 playback/session：args 不同块
