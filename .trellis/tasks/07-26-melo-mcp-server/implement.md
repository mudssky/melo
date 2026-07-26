# 实施：Melo MCP Server

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| **A0** `cli-machine-contract` + `cli-tools-catalog` | 硬 | 错误字段 + 工具名表 |
| **A1** playback + session | 硬（主路径） | select/skip/bootstrap 等 |
| **A2** async-tasks | 软 | `tasks_wait` tool 可后加 |
| events-watch | 软 | 长流 tool 二期 |
| `ApiClient` / daemon discovery | 已有 | |

**开工门闩**：A0+A1 主命令合并后再 start 本任务；A2 可并行但 tools 可选。

## 步骤

1. **选型 spik**（短）  
   评估 Rust MCP SDK vs 手写：能 list/call 即可；记录选择于 PR。
2. **入口**  
   - 方案 A：`[[bin]] name=melo-mcp path=src/bin/melo_mcp.rs`  
   - 方案 B：`melo mcp` → 同代码路径  
   宿主文档给可复制 `command`/`args`。
3. **模块骨架**  
   `src/mcp/mod.rs`：stdio 读写循环；初始化 tracing 不污染 stdout（日志走 stderr）。
4. **工具注册表**  
   从 `tools_catalog::all_tools()` 过滤 `mcp_expose: true` **或** 显式 allowlist 数组（一期 allowlist 更稳）：  
   `status, play, pause, next, prev, queue_add, queue_show, queue_select, library_search, library_scan, bootstrap, …`
5. **tools/call 实现**  
   每个 tool → 解析 args → `ApiClient` 方法 → 序列化结果；错误 → isError + A0 字段 JSON 文本。
6. **daemon 连接**  
   复用 CLI 只读 observe；失败返回 `daemon_unavailable`。
7. **出声 description**  
   生成 schema description 时拼接 catalog 的 `starts_server_audio`。
8. **文档**  
   `docs/mcp.md` 或 README 节：  
   ```json
   { "mcpServers": { "melo": { "command": "melo-mcp", "args": [] } } }
   ```
   （路径以实际 bin 为准）
9. **smoke**  
   - `scripts/mcp-smoke.sh` 或 Rust 测：spawn、initialize、tools/list、tools/call status  
   - 需 daemon 的测标 `#[ignore]` 或 harness
10. **feature 门**（可选）  
    `mcp` feature 减默认依赖；文档写 `cargo build --bin melo-mcp`。

## 文件列表

| 文件 | 操作 |
|---|---|
| `src/bin/melo_mcp.rs` 和/或 `src/cli` mcp 子命令 | 新建 |
| `src/mcp/**` | 新建 |
| `Cargo.toml` | bin/deps |
| `docs/mcp.md` 或 README 段 | 新建/改 |
| `tests/mcp_smoke.rs` 或 `scripts/mcp-smoke.sh` | 新建 |
| `src/cli/tools_catalog.rs` | 只读或加 `mcp_expose` 字段（小改） |

**禁止**：复制 PlayerService；新建 SQLite 连接。

## 验证命令

```bash
cargo build -q --bin melo-mcp   # 或 melo mcp --help
# smoke：按 docs 对 stdio 发 initialize + tools/list
# 有 daemon：
# … tools/call status
cargo test -q --test mcp_smoke  # 若有
```

跳过全仓 qa 除非合并前；规划阶段不跑。

## 完成定义（DoD）

- [ ] 宿主可配置 stdio 启动
- [ ] tools/list ≥5 主路径
- [ ] 至少 status（或 bootstrap）call 成功打到 daemon
- [ ] 错误含 A0 风格字段
- [ ] 文档含安装/配置示例
- [ ] 无 domain 播放状态机复制（review 检查）
- [ ] 工具名与 catalog 可追溯映射

## 回滚

删 bin/mcp 模块；CLI 主路径不受影响。

## 顺序

```text
A0 → A1 → (A2 可选) → 本任务 → melo-agent-skill 收口 MCP 章
```
