# 实施：CLI 播放语义对齐 select/skip

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| `07-26-cli-machine-contract` | 硬 | emit / exit |
| HTTP API select/skip | 已存在 | `src/api/queue.rs` / `player.rs`；`daemon/server.rs` 已挂路由 |
| `07-26-cli-tools-catalog` | 软同 PR 或后补 | 更新 `starts_server_audio=false` 三行 |
| Web playback-hardening | 并行 | **不**改 domain；冲突以 Web 语义表为准 |

可与 `cli-session-content-surface` **并行**（错峰 args/client 块）。

## 步骤

1. **ApiClient**（`src/cli/client.rs`）  
   - `queue_select(index: usize) -> MeloResult<PlayerSnapshot>` → `POST /api/queue/select` + body  
   - `skip_next() / skip_prev()` → `POST /api/player/skip-next|skip-prev`  
   复用 `post_json` / `post_json_with_body`。
2. **args**（`src/cli/args.rs`）  
   - `QueueCommand::Select { index: usize }` about 写明 *without starting server audio*  
   - `PlayerCommand::SkipNext` / `SkipPrev`（clap rename `skip-next` / `skip-prev`）
3. **run**（`src/cli/run.rs`）  
   - 新 match 臂：daemon_client → 调用 → `emit_success(snapshot)`  
   - **禁止**复用 `Command::Next` 路径  
   - 错误走 A0 `emit_error`（替换旧 `print_unavailable_and_error` 若已迁）
4. **catalog**  
   三行 ToolSpec：name `queue.select` / `player.skip_next` / `player.skip_prev`；openapi_path 对齐；`starts_server_audio: false`；`mutates_queue: false`。
5. **测试**  
   - 扩 `tests/cli_remote.rs` 或 `tests/cli_control_plane.rs`：  
     - select 后 JSON 含新 current  
     - skip-next 推进  
     - daemon down → exit 3（若 harness 已有）  
   - 可选单元：args parse `player skip-next`
6. **help 文案**  
   确认 `--help` 出现新子命令（`cli_help` 可加 assert 字符串）。
7. **不改** `docs.rs` 除非缺登记（已有则 skip `pnpm docs:api:check`）。

## 文件列表

| 文件 | 操作 |
|---|---|
| `src/cli/client.rs` | 加 3 方法 |
| `src/cli/args.rs` | Queue/Player 枚举块 |
| `src/cli/run.rs` | 对应臂 |
| `src/cli/tools_catalog.rs` | 补行（若 A0 catalog 已合） |
| `tests/cli_remote.rs` 和/或 `tests/cli_control_plane.rs` | 扩 |
| `tests/cli_help.rs` | 可选 help 字符串 |

## 验证命令

```bash
cargo test -q --test cli_remote
cargo test -q --test cli_control_plane
cargo test -q --test cli_help
# 手工（daemon 已起）：
# melo queue add <id> ...
# melo queue select 1 --format json | jq
# melo player skip-next --format json | jq
# melo next   # 仍为出声路径，勿混用
```

不跑全仓 test / 全量 qa（规划与实现冒烟用上述窄测）。

## 完成定义（DoD）

- [ ] CLI 可 `queue select` / `player skip-next|skip-prev` 且 JSON 含更新后 snapshot
- [ ] 顶层 `next`/`prev` 行为与文案未改成不出声
- [ ] catalog（若存在）三命令 `starts_server_audio=false`
- [ ] 失败 envelope + exit 符合 A0
- [ ] 相关 `tests/cli_*` 绿
- [ ] 无 domain/player 语义改动（diff 可证）

## 回滚

回退 CLI 绑定即可；HTTP 保持。

## 并行 / 冲突

- `args.rs`：只改 QueueCommand / PlayerCommand 尾部新增变体  
- `client.rs`：文件尾追加方法  
- 与 async-tasks / events：无文件冲突
