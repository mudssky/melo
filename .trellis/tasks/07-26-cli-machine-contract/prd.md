# CLI 机器可读契约

## 状态
**planning · Wave A0 · P0**

## 目标
统一 CLI 成功/失败输出与退出码，让 Agent/脚本可稳定解析，成为 MCP 与后续命令的公共底座。

## In scope
- 全局 `--format json|pretty|human`（或等价 `--json`）贯通业务命令
- 成功：JSON 写 stdout（默认 compact 或保持 pretty 兼容策略写清）
- 失败：统一 envelope（`ok/code/message/hint/api_code`）
- 退出码：0/1/2/3/4（见父 design）
- 抽出 `emit_success` / `emit_error` helper；收敛 library/playlist 重复 decode 到 `ApiClient`（最小必要）
- 更新 `tests/cli_remote.rs` / 相关单元测

## Out of scope
- 新业务子命令
- MCP server
- 改 OpenAPI 业务字段语义

## 依赖
- 无（本树起点）。Web `api-contract-ci` 可并行，错峰 `docs.rs`。

## 验收
- [ ] 至少 status/queue/library/playlist 在 `--format json` 下可 `jq` 解析
- [ ] daemon 不可用时 exit=3 且 envelope `code=daemon_unavailable`
- [ ] api_error 保留数字 code
- [ ] 现有 cli 集成测绿；破坏性变更有兼容说明
