# 实施：CLI 工具目录可发现

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| `07-26-cli-machine-contract` | **硬** | 需要 `emit_success` / `OutputFormat`；可在 contract 末段重叠开发 |
| 父 design 字段表 | 契约 | name/args/openapi/mutates/starts_server_audio |
| A1/A2 命令 | 软 | 表可先留位或 A1 合入时补行 |

**不**依赖 MCP；**不**改 domain。

## 步骤

1. **落地模块**  
   新建 `src/cli/tools_catalog.rs`：定义 `ToolSpec`、`ArgSpec`、`DangerLevel`；`pub fn all_tools() -> Vec<ToolSpec>`。
2. **填充主路径条目（一期最小集）**  
   - status / play / pause / toggle / next / prev / stop  
   - queue：add/show/remove/move/clear/play（select 预留或空注释 TODO 由 A1 填）  
   - library：scan/list/search/show/stats/organize  
   - playlist：常用 CRUD/load/preview  
   - daemon：status/start/stop（子集）  
   - db：query（maintenance）  
   每条填齐 `starts_server_audio` / `mutates_queue` / `needs_daemon`。
3. **args**  
   在 `src/cli/args.rs` 增加 `Tools { #[arg(long)] json: bool }` 或依赖全局 `--format`；优先全局 format，避免双 flag 冲突。
4. **run 分发**  
   `run.rs`/`dispatch.rs`：`Command::Tools` → `emit_success(catalog)`；无需 daemon observe（除非未来加 live probe）。
5. **mod 导出**  
   `src/cli/mod.rs` 声明模块；可选 `pub use tools_catalog::ToolSpec` 供 MCP 后续引用。
6. **测试**  
   - `tests/cli_tools.rs`（新建）或扩 `tests/cli_help.rs`：  
     - stdout JSON 可解析  
     - 含 `play`/`status`/`library.scan`  
     - `next` 的 `starts_server_audio == true`  
   - 单元：`tools_catalog` 内 assert 无重复 `name`。
7. **文档一句**  
   在 `docs/roadmap-agent-cli-mcp.md` 或 help after_text：Agent 优先 `melo tools --format json`。
8. **与 A1 衔接**  
   PR 描述注明：playback-semantic-parity 合入时必须更新 select/skip 行。

## 文件列表（本任务触摸）

| 文件 | 操作 |
|---|---|
| `src/cli/tools_catalog.rs` | 新建 |
| `src/cli/mod.rs` | 改 |
| `src/cli/args.rs` | 仅 Tools 块 |
| `src/cli/run.rs` 或 `dispatch.rs` | 仅 Tools 臂 |
| `tests/cli_tools.rs` 或 `tests/cli_help.rs` | 新建/扩 |
| `docs/roadmap-agent-cli-mcp.md` | 可选一句 |

**禁止**：改 `src/domain/**`、`src/api/**`（本任务）。

## 验证命令

```bash
cargo test -q --test cli_help
cargo test -q --test cli_tools   # 若新建
# 手工：
# melo tools --format json | jq '.tools | map(.name)'
# melo tools --format json | jq '.tools[] | select(.name|test("next")) | .starts_server_audio'
```

规划阶段不跑全仓 `pnpm qa` / 全量 `cargo test`。

## 完成定义（DoD）

- [ ] `melo tools`（或等价）在 json 下输出可 jq 的 tools 数组
- [ ] 主路径 ≥10 条含正确 `needs_daemon` / 出声字段
- [ ] `db.query` 标记 `danger_level=maintenance` 且 `local_only=true`
- [ ] 测试覆盖解析与关键语义字段
- [ ] 无第二套 MCP 私有表
- [ ] relatedFiles 与 task.json 已指向上述路径

## 回滚

整 PR 回退；删除 `Tools` 子命令与 `tools_catalog.rs` 即可，无 DB 迁移。

## 并行注意

- 与 machine-contract：先合 emit，再合本任务打印
- 与 playback/session：错峰 `args.rs` 枚举块；catalog 行由后合者补
