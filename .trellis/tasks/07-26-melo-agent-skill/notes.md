# Notes · melo-agent-skill

## 交付
- `.agents/skills/melo-control/SKILL.md`（中文主体 + frontmatter）
- `references/playback-semantics.md`（出声表）
- `references/recipes.md`（≥3 配方：静默点歌 / 扫库 wait / 出声播放）
- `docs/roadmap-agent-cli-mcp.md` 链到 skill 路径

## 自检
```bash
test -f .agents/skills/melo-control/SKILL.md
rg -n "starts_server_audio|queue select|tasks wait|daemon_unavailable|melo tools|exit" .agents/skills/melo-control
rg -n "盲 sleep|next 当|SQLite|Anti-Pattern" .agents/skills/melo-control
```

## 未改
- `src/**` 业务代码
- 未 merge dev
