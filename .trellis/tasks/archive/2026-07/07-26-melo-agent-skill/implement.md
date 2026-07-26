# 实施：Melo Agent Skill

## 依赖

| 依赖 | 类型 | 说明 |
|---|---|---|
| A0 machine-contract + tools-catalog | 硬（契约章） | 字段与 `melo tools` 名 |
| A1 playback + session | 硬（配方） | select/skip/bootstrap 真实命令 |
| A2 tasks + watch | 软→硬（长任务章） | 命令稳定后再写死 |
| **A3 melo-mcp-server** | 硬（MCP 章） | 工具名/bin 路径 |
| 父 design / roadmap 备忘 | 引用 | 不复制矛盾表 |

**可提前**：A1 后合并 CLI 章 PR；MCP 章最后补丁。

## 步骤

1. **选定目录**  
   确认仓库 skill 根：优先 `.agents/skills/melo-control/`；若项目规范在 `skills/` 则跟规范，**一种路径写死 task relatedFiles**。
2. **脚手架**  
   ```text
   .agents/skills/melo-control/
     SKILL.md          # frontmatter + 正文
     references/
       playback-semantics.md   # 可选：大表外置
       recipes.md              # 可选
   ```
3. **写 CLI 章（可先合）**  
   - envelope/exit  
   - tools 优先  
   - 出声表  
   - bootstrap/content  
   - 3 配方（命令与 args 与 clap 一致）  
   - Anti-Patterns：SQLite 主路径、next 当 select、盲 sleep  
4. **写长任务章**（A2 后）  
   `tasks show|wait`、`watch --events` 示例。  
5. **写 MCP 章**（A3 后）  
   - bin/`melo mcp` 启动  
   - 工具名列表（与 server allowlist 一致）  
   - 何时选 MCP vs CLI  
6. **交叉链接**  
   - `docs/roadmap-agent-cli-mcp.md`  
   - `docs/mcp.md`（若有）  
   - OpenAPI/daemon docs 命令  
7. **自检清单**（人工）  
   - [ ] 无过时子命令  
   - [ ] select 配方含 `starts_server_audio` 说明  
   - [ ] exit 码表完整  
   - [ ] 无 secret 示例  
8. **不**运行 `task.py start` 改业务；本任务交付纯文档。

## 文件列表

| 文件 | 操作 |
|---|---|
| `.agents/skills/melo-control/SKILL.md` | 新建 |
| `.agents/skills/melo-control/references/*` | 可选新建 |
| `docs/roadmap-agent-cli-mcp.md` | 可选加 skill 路径一句 |
| **不改** `src/**` | — |

若仓库强制 skills 在其它路径，以实目录为准并更新 relatedFiles。

## 验证命令

```bash
# 路径存在
test -f .agents/skills/melo-control/SKILL.md
# 关键字符串（示例）
rg -n "starts_server_audio|queue select|tasks wait|daemon_unavailable" .agents/skills/melo-control
rg -n "exit|envelope|melo tools" .agents/skills/melo-control
# 禁止教坏
# （审阅）不应把「melo next」写为不出声点歌主推荐
```

无强制 `cargo test`；跳过全仓 test。

## 完成定义（DoD）

- [ ] skill 路径可发现  
- [ ] 含出声语义 + exit/envelope  
- [ ] ≥3 可复制配方且命令名真实  
- [ ] 明确禁止：主路径 SQLite、next 当 select、唯一 sleep  
- [ ] MCP 章与 server 工具名一致（A3 后）  
- [ ] 链到 roadmap  

## 回滚

删 skill 目录；无运行时影响。

## 顺序与并行

```text
可与 A1 并行起草 → A2 补 wait/watch → A3 server 后锁定 MCP 章 → 本任务 finish
```

不阻塞 A0 开工。
