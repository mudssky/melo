# MCP 接入与工具速查

在需要配置 Melo MCP 客户端，或确认 10 个官方 `rmcp` 工具的动作参数时读取。

## 两种接入形态

两种方式共享同一套 `MeloMcpServer` 10 工具定义、领域校验与 `library.read_only` 保护；密钥一律通过环境变量引用，不写入配置文件实值。

### 1. Streamable HTTP `/mcp`（远程或 MCPHub 首选）

`melo daemon` 默认启用 `[mcp] http_enabled = true`（可通过环境变量 `MELO_MCP__HTTP_ENABLED=false` 关闭），挂载在 `<MELO_BASE_URL>/mcp`，复用 daemon 的 Bearer Token 鉴权中间件。

客户端配置模板（按实际地址替换占位 URL）：

```json
{
  "mcpServers": {
    "melo": {
      "type": "http",
      "url": "https://melo.example.com/mcp",
      "headers": {
        "Authorization": "Bearer ${MELO_API_TOKEN}"
      }
    }
  }
}
```

### 2. stdio 子命令 `melo mcp`（本机按需由客户端拉起）

`melo mcp` 通过 stdio 提供 JSON-RPC，日志走 `stderr`；通过 `MELO_BASE_URL`（留空则自动读取本机 daemon 注册表）与 `MELO_API_TOKEN` 连接 daemon。

```json
{
  "mcpServers": {
    "melo": {
      "command": "melo",
      "args": ["mcp"],
      "env": {
        "MELO_BASE_URL": "http://127.0.0.1:38123",
        "MELO_API_TOKEN": "${MELO_API_TOKEN}"
      }
    }
  }
}
```

## 10 个高内聚工具速查

多 MCP server 共存时，优先按宿主全限定名（如 `melo:melo_status`）调用，避免同名冲突。

| 工具名 | 意图 | 关键动作与约束 |
| --- | --- | --- |
| `melo_status` | 查看运行态全景 | 只读；返回 daemon 健康、播放快照、可选音频引擎规格与当前任务 |
| `melo_library_search` | 曲库检索与扫描 | `search`（支持 SmartQuery）/ `list` / `stats` / `scan` |
| `melo_playback_control` | 播放控制 | `play` / `pause` / `toggle` / `stop` / `next` / `prev` / `skip_next` / `skip_prev` / `seek` / `volume` / `mute` / `unmute` / `mode`（静默切曲用 `skip_next` / `skip_prev`） |
| `melo_queue_manage` | 队列维护 | `show` / `add` / `insert` / `play_index` / `select_index` / `remove` / `move` / `clear`（静默选中用 `select_index`） |
| `melo_playlist_manage` | 歌单维护 | `list` / `show` / `create` / `rename` / `delete` / `add_songs` / `remove_songs` / `load` / `sync`（`load` 默认 `autoplay=false`） |
| `melo_track_inspect` | 单曲详情与歌词 | 查询详情、封面与带时间轴歌词，支持 `refresh=true` 强制刷新 |
| `melo_track_update_tags` | 标签与歌词写回 | 原子写回标题/艺人/专辑/流派/曲目号/歌词并刷新索引；受 `library.read_only` 保护 |
| `melo_audio_output` | 音频输出设备 | `status`（设备与采样率）/ `configure`（切换输出设备与独占模式开关） |
| `melo_plugin_discover` | `rquickjs` 插件发现与调用 | `list` / `search_tracks` / `search_lyrics` / `scrape_metadata` / `import_playlist` |
| `melo_plugin_import_track` | 在线缓存与一键入库 | `cache_stream`（边播边缓存）/ `import_to_library`（下载 + 原子内嵌标签 + 入库） |

## 最小验收

1. 触发 `melo_status`，确认返回当前版本与播放状态；
2. 触发 `melo_library_search`（`action=stats`），确认曲库可读且鉴权正常。
