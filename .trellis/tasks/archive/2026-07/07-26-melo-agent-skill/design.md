# 设计：Melo Agent Skill

## 1. 目标与边界

- **做**：可安装/可引用的 Agent skill——教清 daemon 发现、tools 目录、出声语义、exit/envelope、长任务 wait/watch、CLI vs MCP、安全边界。
- **不做**：实现 MCP/CLI 业务；改 domain；把 skill 写成第二套 API 规范（规范以 OpenAPI + 父 design 为准）。
- **形态**：符合仓库/AGENTS skill 约定的 `SKILL.md` + 可选 `references/`。

## 2. 方案决策

| 决策 | 选择 | 理由 |
|---|---|---|
| 落盘路径 | `.agents/skills/melo-control/SKILL.md`（或项目已有 skills 根） | 宿主可发现；与 melo 控制面同名 |
| 语言 | 中文主体 + 命令/字段英文原样 | 与 Trellis 文档一致 |
| 触发 | melo、播控、扫库、点歌、MCP、queue select | frontmatter |
| 分层写作 | **CLI 章可在 A1 后预写**；**MCP 章等 melo-mcp-server 工具表稳定** | 父 implement 顺序 |
| 权威引用 | 链 `docs/roadmap-agent-cli-mcp.md`、父 design 出声表、OpenAPI、`melo tools` | 单源 |
| 配方数 | ≥3 可复制 | 验收 |

## 3. 内容架构（必须章节）

1. **何时用本 skill** / 非目标（不听感 UI、不直连 SQLite 主路径）  
2. **发现 daemon**：`melo daemon status`、默认端口/配置入口（不写 secret）  
3. **机器契约**：`--format json`、envelope 字段、exit 0/1/2/3/4  
4. **先读 tools**：`melo tools --format json`  
5. **出声语义表**（完整四列，禁止把 next 当 select）  
6. **会话与内容**：bootstrap / track content  
7. **长任务**：`tasks wait`；**事件**：`watch`；禁止唯一策略 sleep  
8. **CLI vs MCP**：脚本/人 → CLI；宿主 tool calling → MCP；同语义  
9. **危险面**：`db query` maintenance；organize apply；playlist delete  
10. **配方**（≥3）：  
    - 点歌不出声（search → queue add → queue select）  
    - 扫库等待（scan → tasks wait）  
    - 搜库入队出声（search → queue add → play/next 显式）  
11. **MCP 配置摘录**（A3 后）：command 路径、主 tools 名  
12. **故障**：exit 3 daemon；api_error 读 api_code  

## 4. 与代码树边界

| 路径 | 本任务 |
|---|---|
| `.agents/skills/melo-control/**` | **主交付** |
| `docs/roadmap-agent-cli-mcp.md` | 反向链一句（可选） |
| `src/cli/**` | **不改**（除非极薄校验脚本，默认不） |
| `tests/cli_*` | 不强制；可用人工 checklist |

## 5. 依赖关系（A0/A1/A3）

```text
A0 contract + catalog  ──► skill「契约/tools」章可写
A1 select/bootstrap    ──► skill「播放/会话」章与配方
A2 wait/watch          ──► skill「长任务」章
A3 mcp-server          ──► skill「MCP」章与工具名表   ← 收口
```

## 6. 风险

| 风险 | 缓解 |
|---|---|
| 命令名漂移 | 以 catalog/MCP 注册表为准；合并前 diff 命令字符串 |
| 教坏 Agent 用 next 点歌 | 配方与反例并列 |
| 教 sleep | 显式 Anti-Patterns 节 |

## 7. 非目标

- 多宿主 Deep RP 人设  
- 自动 skillhub 发布流水线（可后置）  
- 替代 OpenAPI

## 8. 验证

- 文件可被宿主/路径约定发现  
- 人工审阅：出声表、exit、3 配方、禁止项  
- 可选：链接存在性（roadmap/mcp.md）
