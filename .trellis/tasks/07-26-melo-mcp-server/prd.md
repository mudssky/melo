# Melo MCP Server

## 状态
**planning · Wave A3 · P2**

## 目标
提供 stdio MCP server，把主路径能力暴露为带 schema 的 tools，供 Cursor/Claude 等宿主调用；**零第二业务层**。

## In scope
- `melo mcp` 或独立 bin `melo-mcp` stdio
- 工具集：status、play 控制、queue select/add、library search/list/scan、playlist 常用、tasks wait（若 A2 完成）
- 参数 JSON schema；错误映射 A0 envelope 字段
- 复用 `ApiClient` + daemon discovery
- 简短 README：如何挂宿主
- smoke：list tools + 调 status

## Out of scope
- 一次 mirror 全部 OpenAPI
- OAuth/远程 MCP
- 写 SQLite 工具（db query 可选只读 tool，须标危险级）

## 依赖
- **A0** 契约与 **A1** 主命令稳定；A2 工具可选接入
- tools-catalog 同构优先

## 验收
- [ ] 宿主可 list tools
- [ ] 至少 5 个主路径 tool 可成功调 daemon
- [ ] 文档含安装/配置示例
- [ ] 无 domain 复制粘贴播放状态机
