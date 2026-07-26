# Notes · cli-session-content-surface

## 交付
- `melo bootstrap` → `GET /api/bootstrap` → `ClientBootstrapSnapshot`（含 `runtime` / `default_playback_mode`）
- `melo track content --song-id <id>` → `GET /api/tracks/content`
- 只读：`observe_read_only_daemon` + `emit_success`；不出声、不改 queue
- catalog：`bootstrap` / `track.content`（`starts_server_audio=false`）
- 文档：恢复现场用 bootstrap/content，勿用 db query

## 验证
```bash
cargo test -q --test cli_session_content
cargo test -q --lib cli::tools_catalog::
cargo test -q --lib cli::dispatch::
cargo test -q --test cli_help
cargo test -q --test cli_tools
```

## 未改
- client 方法（已有）
- API / domain / Web
