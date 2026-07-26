# CLI 工具目录可发现

## 状态
**planning · Wave A0 · P1**

## 目标
提供机器可读命令目录，供 MCP 生成与 Agent skill 引用，消灭「只靠 --help 人话」。

## In scope
- `melo tools --json` 和/或 `melo help --json`
- 每条：name、summary、args schema（可简化）、needs_daemon、mutates_queue、starts_server_audio、openapi_path（可空）、danger_level
- 与父 design 字段对齐；覆盖主路径命令（play/queue/library/playlist/status/daemon 子集可分期）
- 测试：json 可解析、关键命令存在、出声语义字段正确

## Out of scope
- 完整 JSON Schema 生成全部 clap 派生（可简化手写/半自动表）
- MCP 实现本身

## 依赖
- **硬依赖** `cli-machine-contract` 的 JSON 输出 helper（可末段并行）

## 验收
- [ ] `melo tools --json` 输出数组/对象可 jq
- [ ] select/skip 类命令上线后 catalog 含 `starts_server_audio=false`（A1 后更新或预留）
- [ ] 文档一句：Agent 优先读 tools 再调命令
