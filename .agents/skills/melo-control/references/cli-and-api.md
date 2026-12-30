# CLI 与 HTTP API 参考

在未接入 MCP、需要脚本编排/事件等待/数据库维护/自更新，或需调用 MCP 未覆盖的 v2 HTTP 端点时读取。

## Agent 优先的 CLI 命令

所有查询和控制命令均支持全局 `--format json` 输出，便于脚本直接解析：

```bash
# 机器可读工具目录与只读全量会话快照（执行未知命令前先查 tools）
melo tools --format json
melo bootstrap --format json

# 播放、队列、曲库与歌单
melo status --format json
melo player skip-next                  # 静默切下一首，不启动服务端出声
melo queue select 0                    # 静默选中队首
melo library search "artist:Aimer" --format json
melo track content --song-id 1 --format json
melo playlist load Favorites           # 默认静默入队；加 --play 立即播放

# 后台任务等待与实时事件流（替代盲目 sleep/轮询）
melo tasks show --format json
melo tasks wait --timeout-ms 60000 --format json
melo watch --events library,playlists,player --max-events 1

# Daemon、配置、数据库与自更新
melo daemon status --json
melo daemon doctor --json
melo config show
melo db doctor
melo db query "SELECT id, title, artist FROM songs LIMIT 20" --format json
melo db import-beets --src ./beets.db --dry-run
melo update --check
```

## 常用环境变量

| 变量 | 用途 |
| --- | --- |
| `MELO_BASE_URL` | 目标 daemon 地址（留空自动发现本机受管 daemon） |
| `MELO_API_TOKEN` | 静态 Bearer Token（非空时启用鉴权，仅通过请求头传递） |
| `MELO_DATA_DIR` | 统一应用数据目录（配置、SQLite、日志与缓存基准目录） |
| `MELO_CONFIG_PATH` | 显式指定 `config.toml` 路径 |
| `MELO_UPDATE_MIRROR` | `melo update` 下载镜像前缀 |

## 远端鉴权与 `x-melo-media-ticket`

- 普通 HTTP API：携带请求头 `Authorization: Bearer <MELO_API_TOKEN>`。
- 静态 token **禁止**通过 URL query（如 `?token=`）传递。
- 需要访问受保护的流媒体或 WebSocket 时，先用 Bearer Token 请求 `GET /api/auth/status` 获取 30 分钟有效的 `x-melo-media-ticket`，再凭 ticket 建立媒体或 WS 连接。

## v2 核心 HTTP 路由速查

动态接口契约以运行中 daemon 的 `GET /api/openapi.json` 为准，以下为常用高价值分组：

- **系统与健康**：`GET /api/health`、`GET /api/system/health`、`GET /api/bootstrap`、`GET /api/tasks/current`、`GET /api/auth/status`
- **播放与输出控制权**：`POST /api/player/{play,pause,toggle,stop,next,prev,skip-next,skip-prev,volume,mute,unmute,mode,seek}`、`GET/POST /api/player/output/{status,acquire,release,heartbeat,steal}`
- **音频引擎**：`GET /api/audio/{devices,status,meter}`、`POST /api/audio/config`
- **曲库、Sidecar 与偏好**：
  - 曲库与根：`GET/POST /api/library/roots`、`POST /api/library/scan/{start,cancel}`、`GET /api/library/scan/status`、`GET /api/library/{songs,albums,artists,folders,search,stats,recent}`
  - 曲目资源与写回：`GET /api/library/songs/{id}`（含 `audio_hash`）、`GET /api/library/songs/{id}/{lyrics,artwork,stream}`、`PATCH /api/library/songs/{id}/tags`、`POST /api/library/sidecars/{scan,pack}`
  - 喜欢与半星评分：`PATCH /api/library/songs/{id}/preference`、`GET/PUT /api/user/view-preferences/{view_key}`
- **歌单与多格式导入导出**：`GET/POST /api/playlists`、`POST /api/playlists/import/{preview,server-files,server-dir}`、`GET /api/playlists/{name}/export`、`POST /api/playlists/{name}/{load,add,remove,rename}`
- **听歌统计与设备**：`POST /api/stats/play-events`、`POST /api/stats/play-events/batch`（按 `client_event_id` 幂等去重）、`GET /api/stats/{overview,songs/{id}}`、`GET/PUT/DELETE /api/devices/{device_id}`
- **插件平台**：`GET /api/plugins`、`POST /api/plugins/{search,lyrics,metadata,playlist/import,stream/cache,import}`
