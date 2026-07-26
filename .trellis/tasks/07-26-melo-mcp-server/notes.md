# Notes · melo-mcp-server

## 选型
手写 **stdio NDJSON JSON-RPC**（initialize / tools/list / tools/call），不引入重 SDK。

## 交付
- bin：`melo-mcp`（`src/bin/melo_mcp.rs`）
- 模块：`src/mcp/{mod,protocol,tools}.rs`
- 工具名与 `tools_catalog` **同构 allowlist**（≥20 主路径；list ≥5）
- 错误：tool result `isError` + A0 字段 JSON 文本
- 文档：`docs/mcp.md`；脚本：`scripts/mcp-smoke.sh`
- ApiClient 补 `get_json` / `post_json_data` / `post_json_typed` 供 library/playlist 通用调用

## 验证
```bash
cargo test -q --lib mcp::
cargo test -q --test mcp_smoke
bash scripts/mcp-smoke.sh
# 有 daemon 时：
# MELO_BASE_URL=http://127.0.0.1:PORT bash scripts/mcp-smoke.sh
```

## 未做
- 远程 MCP / OAuth
- watch 长流 tool
- organize apply / db 写
- 未 merge dev
