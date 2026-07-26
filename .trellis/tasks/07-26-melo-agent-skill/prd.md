# Melo Agent Skill

## 状态
**planning · Wave A3 · P2**

## 目标
交付可安装/可引用的 Agent skill：教清如何发现 daemon、读 tools、出声语义、安全边界、CLI vs MCP 选用。

## In scope
- skill 文档（中文主体，符合 AGENTS skill 约定）
- 章节：安装与 discovery、`tools --json`、播放语义表、长任务 wait/watch、db query 旁路、危险命令、与 Web 听感无关的控制面边界
- 示例命令配方（点歌不出声、扫库等待、搜库入队）
- 指向 `docs/roadmap-agent-cli-mcp.md` 与 OpenAPI

## Out of scope
- 实现 MCP（由 melo-mcp-server）
- 改业务代码（除非 skill 校验脚本极薄）

## 依赖
- A0+A1 事实稳定；MCP 段等 melo-mcp-server
- **可提前**写 CLI 章与 A1 并行，最后合并 MCP

## 验收
- [ ] skill 路径可被宿主发现（仓库约定目录）
- [ ] 含出声语义与 exit/envelope 说明
- [ ] 含至少 3 条可复制配方
- [ ] 明确禁止：主路径直连 SQLite、把 next 当 select
