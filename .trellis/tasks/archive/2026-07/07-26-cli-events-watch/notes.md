# Notes · cli-events-watch

## 交付
- `melo watch [--events library,playlists[,player]] [--max-events N]`
- stdout **NDJSON** 一行一事件：`{"ok":true,"stream":"library","event":{...}}`
- 连接现有 WS：`/api/ws/library`、`/api/ws/playlists`、`/api/ws/player`（同源 EventBus；不改协议、不链 ratatui）
- 非法 kind → exit 2 `usage`；daemon down / 中途断开 → exit 3 `daemon_unavailable`；Ctrl+C → exit 0
- catalog：`watch` + `long_running_stream` + `starts_server_audio=false`
- 文档：禁止盲 sleep 轮询库变更，用 watch

## 验证
```bash
cargo test -q --lib watch
cargo test -q --test cli_watch
cargo test -q --test cli_help
cargo test -q --lib tools_catalog
cargo test -q --lib dispatch
```

## 手工剧本
```bash
# A
melo watch --events library,playlists
# B
melo library scan <path>
# A 出现 scan_completed 类 NDJSON；Ctrl+C → 0
```
