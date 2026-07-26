# 实施：CLI/WS 事件 watch

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| `07-26-cli-machine-contract` | 硬 | 连接失败 envelope/exit；stream 模式例外写进 help |
| 现有 WS 路由与 EventBus | 已有 | 不改协议 |
| Web ws-client-library-refresh | 并行 | 各吃同源事件 |
| async-tasks | 并行 | 无强依赖；skill 可组合 wait+watch |

## 步骤

1. **URL 工具**  
   从 daemon base（`http://127.0.0.1:PORT`）生成 `ws://.../api/ws/library` 等；测单测。
2. **args**  
   ```text
   Watch {
     #[arg(long, value_delimiter=',', default="library,playlists")]
     events: Vec<String>,
     #[arg(long, default=false)]
     include_player: bool,  # 或 events 含 player
   }
   ```
3. **`src/cli/watch.rs`**  
   - 解析 kinds → 路径列表  
   - 对每个 path 建连接（一期可 **串行多任务 select!** 多路并发读）  
   - 读 Text Message → 解析 JSON → 包元数据 → `writeln!(stdout)` flush  
   - `tokio::signal::ctrl_c` → 优雅关连接 → exit 0  
4. **run 接入**  
   `Command::Watch` → `watch::run(...)`；**不**走普通 emit_success 包数组。
5. **错误路径**  
   discover daemon 失败 → emit_error exit 3；非法 kind → exit 2。
6. **catalog**  
   `watch`：long_running、needs_daemon、starts_server_audio=false；args events。
7. **测试**  
   - `tests/cli_watch.rs`：  
     - kind 校验  
     - 可选：spawn axum 测试路由推一条 LibraryEvent，CLI 超时读取一行  
   - 无稳定 mock 时：文档手工剧本 + 单测 URL/parse 必须有  
8. **Cargo**  
   若缺 WS 客户端 crate，加入已有 workspace 依赖（与 daemon/tui 对齐版本），**勿**引入 ratatui。
9. **文档**  
   roadmap/skill：用 watch 替代 sleep 轮询库变更。

## 文件列表

| 文件 | 操作 |
|---|---|
| `src/cli/watch.rs` | 新建 |
| `src/cli/mod.rs` | mod |
| `src/cli/args.rs` | Watch 块 |
| `src/cli/run.rs` | 臂 |
| `src/cli/tools_catalog.rs` | 行 |
| `tests/cli_watch.rs` | 新建 |
| `Cargo.toml` | 仅当缺依赖 |

**禁止**：改 event 枚举语义；改 Web 前端；链 TUI。

## 验证命令

```bash
cargo test -q --test cli_watch
cargo test -q --test cli_help
# 手工剧本：
# terminal A: melo watch --events library,playlists
# terminal B: melo library scan <path>
# A 应出现 scan 相关 NDJSON 行；Ctrl+C → exit 0
```

跳过全仓 test。

## 完成定义（DoD）

- [ ] `melo watch` 对 library/playlists 输出 NDJSON
- [ ] 非法 kind / daemon down 符合 A0（非流阶段）
- [ ] Ctrl+C 干净 exit 0
- [ ] 无 ratatui 依赖进入 watch 路径
- [ ] catalog 标明 long_running_stream
- [ ] 测试或可重复手工剧本写入 implement 备注

## 回滚

删 Watch 命令与 `watch.rs`；WS 服务端不动。

## 并行

- 与 async-tasks 并行；共享仅 `args.rs` 顶层枚举——各加各的变体
- 与 MCP：A3 可将 watch 映射为 tool（可选，非本任务）
