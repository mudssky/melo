# 重写 Melo 项目 Skill（melo-control）

## Goal

按 Melo v2.0.0 实际能力与 `skill-dev-guidelines` 规范彻底重写 `.agents/skills/melo-control`：瘦身 frontmatter `description`、清理与源码不一致的过时描述、补全 v2 新能力与 Agent 最佳实践，并按需采用渐进式 `references/` 分层结构。

## 现状问题盘点

1. **鉴权描述已过时**：当前 `SKILL.md` 仍写着“WS 支持 query `?token=<token>`”，而 v2 实际已禁用静态 token URL 传递，远端媒体与 WS 改由 `GET /api/auth/status` 签发 30 分钟有效的 `x-melo-media-ticket`。
2. **`description` 偏长且列举功能清单**：未按瘦身预算收口到简短消歧描述。
3. **v2 新增能力与 CLI 工作流缺失**：
   - 未覆盖 Agent 友好的 CLI 协议面：`melo tools --format json`、`melo bootstrap --format json`、`melo tasks wait`、`melo watch`、`melo update`、`melo db import-beets`；
   - 未覆盖曲库与播放新能力：外置 sidecar 封面/歌词优先与写回规则、喜欢与半星评分、多格式歌单导入导出、听歌统计与离线播放事件补报、流式转码档位与 `audio_hash` 标识；
   - 未说明 Tauri v2 桌面端与自托管 daemon 的共存/复用边界。
4. **结构未分层**：MCP 配置示例、HTTP 路由速查与 CLI 速查混在主文件，缺少按需读取的 `references/`。

## 待讨论决策

- Skill 定位边界：是否仍保持单一 `melo-control`（面向远程操控/自托管使用/MCP & CLI 调度），还是同时拆分或涵盖 Melo 开发运维指引？
- 同步范围：是否只在 `apps/melo/.agents/skills/melo-control` 维护，还是同步发布/链接到个人全局 skill 或 `hubs/agent-hub/skills`？

## Acceptance Criteria

- [x] 确认 Skill 边界、受众与是否需要同步到全局 Skill 目录（1A / 2A / 3A：单一 `melo-control`、`SKILL.md` + `references/`、仓内 `.agents/skills` 真源 + `.claude/skills` 相对软链）
- [x] 按 `skill-dev-guidelines` 重写 `.agents/skills/melo-control/SKILL.md`（精简 `description`、消除过时 WS 鉴权描述、明确 MCP / CLI / HTTP 选用决策）
- [x] 按需拆分 `references/`（`references/mcp.md`、`references/cli-and-api.md`）
- [x] 与当前源码（`src/cli/args.rs`、`src/mcp/tools.rs`、`src/daemon/server.rs`、`config.example.toml`）逐项核对无漂移
- [x] 通过 `skill-dev-guidelines` 严格结构审计（`audit_skill.py --strict` 0 error / 0 warning）及 `pnpm qa` 校验
