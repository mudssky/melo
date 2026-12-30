---
name: melo-control
description: 通过 MCP、CLI 与 HTTP API 安全控制运行中的 Melo 音乐服务与曲库。Use when 用户要求用 Melo 播放切歌、搜索扫描曲库、管理歌单队列、读写标签歌词、切换音频输出设备、调用搜歌插件或排查运行中的 Melo daemon。
---

# Melo 控制指南

用于指导 Agent 安全操控本机或远端运行中的 Melo daemon。本 skill 只负责运行态控制、查询与维护；不修改 Melo 源码，不在加载时自动安装依赖、注册 MCP 配置、启动 daemon 或改写用户配置。

## 入口选择

| 候选入口 | 选择信号 | 不选用条件 | 最小验证 |
| --- | --- | --- | --- |
| MCP（HTTP `/mcp` 或 stdio `melo-mcp`） | 宿主已连接 Melo MCP 工具，用于日常播放、搜库、歌单、标签与插件控制 | 未接入 MCP、需要事件流/任务等待，或需调用 MCP 未覆盖的高级端点 | 调用 `melo_status` 返回健康与播放快照 |
| `melo` CLI（`--format json`） | 未接 MCP、脚本编排，或需 `tools` / `bootstrap` / `tasks wait` / `watch` / `db` / `update` | 当前环境未安装 `melo` 二进制 | `melo status --format json` 返回有效 JSON |
| 原始 HTTP/WS API | 仅用于访问 MCP 与 CLI 未封装的端点（喜欢/评分、歌单导入导出、sidecar 打包、听歌统计） | 已有等价 MCP 工具或 CLI 子命令 | `GET /api/system/health` 返回 `200` |

降级边界：MCP transport 失败时先明确报告失败原因，仅在目标地址与凭据完全等价时再按上述优先级切换 CLI 或 HTTP，禁止静默切往不同实例或不同凭据。

## 安全与防误操作红线

1. **静默切曲防误发声**：只调整队列索引而不触发服务端本机出声时，使用 `skip_next` / `skip_prev` / `select_index`（`starts_server_audio=false`）。加载歌单默认 `autoplay=false` 静默入队；仅在用户明确要求立即播放时传 `play` / `play_index` / `autoplay=true`。
2. **音频文件即真源与只读保护**：修改标签、封面或歌词会原子写回音频文件本体，并受 `library.read_only` 保护；外置 sidecar 封面/歌词优先于内嵌资源。写回前先核对目标 `song_id` 与字段，未经明确授权不得批量修改曲库原文件。
3. **远端鉴权不泄密**：本机 loopback 默认免登；访问远端或启用 `[auth]` 的 daemon 时，通过环境变量 `MELO_API_TOKEN` 走 `Authorization: Bearer` 鉴权。禁止通过 URL `?token=` 传递静态 token；流媒体与 WebSocket 需先用 Bearer 调 `GET /api/auth/status` 换取短期 `x-melo-media-ticket`。不打印、不落盘真实凭据。
4. **单实例与端口复用**：桌面端或外部受管 daemon 已占用默认端口时直接复用，不要在同一 SQLite 数据目录再拉起第二个 `melo daemon`。

## 执行流程

1. **确认目标与可用入口**：优先探查已有 Melo MCP 工具；无 MCP 时检查 `MELO_BASE_URL`、`MELO_API_TOKEN` 与 `melo` CLI 可用性。
2. **只读探底再变更**：先用 `melo_status`、`melo bootstrap --format json` 或 `melo tools --format json` 核对当前状态、只读开关与可用动作，不猜测命令名或 ID。
3. **按最小副作用执行**：
   - 涉及 MCP 接入或 10 个工具具体动作时，读取 [MCP 接入与工具速查](references/mcp.md)。
   - 涉及 CLI 自动化、数据库/自更新、v2 HTTP 路由或 `x-melo-media-ticket` 时，读取 [CLI 与 HTTP API 参考](references/cli-and-api.md)。
4. **核验终态**：长耗时操作（如曲库扫描）用 `melo tasks wait` 或轮询扫描状态确认完成，而不是盲等 `sleep`；变更后回读状态或快照确认生效。

完成条件：实际使用的入口与目标地址明确，播放/曲库/写回均符合上述红线，且结果已通过状态回读或命令输出核验。
