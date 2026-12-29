---
name: melo-control
description: 通过 CLI、v2 HTTP/WS API 与官方 rmcp MCP 工具安全控制 Melo v2 个人音乐 daemon（播放与队列、本地曲库与内嵌标签、音频设备与独占模式、rquickjs 插件搜歌与一键入库）。
---

# Melo v2 控制面指南

用于指导 Coding Agent 正确调用 Melo v2 daemon 的 **MCP（推荐）**、**CLI** 与 **HTTP/WS API**。

## 鉴权与安全边界

- **本机默认免登**：daemon 监听 `127.0.0.1` / loopback 时可直接访问。
- **远端单 Bearer Token**：连接非本机 daemon 或启用 `[auth]` 时，通过环境变量 `MELO_API_TOKEN`（HTTP 头 `Authorization: Bearer <token>`，WS 支持 query `?token=<token>`）鉴权。
- **静默切曲原则（防误发声）**：
  - 仅切换队列当前索引而不触发 daemon 出声，必须使用 `skip_next` / `skip_prev` 或 `select_index`（描述中标注 `starts_server_audio=false`）。
  - 歌单加载默认 `autoplay=false` 静默入队；仅在用户明确要求立即播放时传 `play` / `play_index` / `autoplay=true`。
- **音频文件即真源**：修改标签/封面/LRC 歌词会原子写回音频文件本体，受 `library.read_only` 全局保护；测试或批量修改前先确认目标曲目。

## 官方 `rmcp` 10 个高内聚工具（首选入口）

支持两种接入形态（共享同一套 `MeloMcpServer` 10 工具定义、领域校验与 `library.read_only` 只读保护）：

1. **Streamable HTTP `/mcp`（远程 / MCPHub 推荐）**：
   - `melo daemon` 默认启用 `[mcp] http_enabled = true`（可通过配置文件或环境变量 `MELO_MCP__HTTP_ENABLED=false` 关闭），直接挂载于 `<MELO_BASE_URL>/mcp`（例如 `http://melo.internal/mcp`）。
   - 复用 daemon 既有的 `Authorization: Bearer <MELO_API_TOKEN>` 鉴权中间件（本机 `127.0.0.1` 免登态可直接访问）。
   - **Claude Code / 通用 Streamable HTTP 客户端配置示例**：
     ```json
     {
       "mcpServers": {
         "melo": {
           "type": "http",
           "url": "http://melo.internal/mcp",
           "headers": {
             "Authorization": "Bearer ${MELO_API_TOKEN}"
           }
         }
       }
     }
     ```
   - **MCPHub 接入示例（Streamable HTTP 上游）**：将上游 URL 指向 `http://melo.internal/mcp`（或 daemon 监听地址 `/mcp`），在请求头注入 `Authorization: Bearer <MELO_API_TOKEN>`，即可按需归入音乐/自托管工具分组统一托管。
2. **独立 stdio `melo-mcp`（本机免常驻端口按需启动）**：
   - 启动入口：`melo-mcp`（stdio JSON-RPC，日志走 `stderr`；通过 `MELO_BASE_URL` 或本机 daemon 注册表发现服务）。

| 工具名 | 意图 | 关键动作 / 备注 |
| --- | --- | --- |
| `melo_status` | 查看运行态全景 | daemon 健康、播放快照、可选音频引擎规格与任务 |
| `melo_library_search` | 本地曲库检索与扫描 | `search` / `list` / `stats` / `scan` |
| `melo_playback_control` | 播放控制 | `play`/`pause`/`toggle`/`stop`/`next`/`prev`/`skip_next`/`skip_prev`/`seek`/`volume`/`mute`/`unmute`/`mode` |
| `melo_queue_manage` | 队列维护 | `show`/`add`/`insert`/`play_index`/`select_index`/`remove`/`move`/`clear` |
| `melo_playlist_manage` | 歌单维护 | `list`/`show`/`create`/`rename`/`delete`/`add_songs`/`remove_songs`/`load`/`sync` |
| `melo_track_inspect` | 曲目详情与歌词 | 查询详情、内嵌封面快照与带时间轴 LRC，支持 `refresh=true` |
| `melo_track_update_tags` | 内嵌标签原子写回 | 更新标题/艺人/专辑/流派/曲目号/LRC 歌词并刷新索引（受 `read_only` 保护） |
| `melo_audio_output` | 声卡与独占模式 | `status`（设备与采样率）/ `configure`（切换输出设备与独占/Bit-Perfect） |
| `melo_plugin_discover` | `rquickjs` 插件发现与调用 | `list` / `search_tracks` / `search_lyrics` / `scrape_metadata` / `import_playlist` |
| `melo_plugin_import_track` | 在线缓存与一键入库 | `cache_stream`（边播边缓存）/ `import_to_library`（原音质下载 + `lofty` 原子内嵌 + 入库） |

## 常用 v2 HTTP / WS 路由速查

- **音频引擎**：`GET /api/audio/devices`、`GET /api/audio/status`、`POST /api/audio/config`、`GET /api/audio/meter`、`WS /api/ws/audio/meter`
- **内嵌标签写回**：`PATCH /api/library/songs/{id}/tags`
- **插件平台**：`GET /api/plugins`、`POST /api/plugins/{search,lyrics,metadata,playlist/import,stream/cache,import}`
- **完整 OpenAPI 契约**：见仓库 `docs/openapi/melo.openapi.json`（改路由后执行 `pnpm docs:api`）。
