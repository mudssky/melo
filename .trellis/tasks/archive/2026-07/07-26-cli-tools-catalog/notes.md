# Notes · cli-tools-catalog

## 交付
- `src/cli/tools_catalog.rs`：静态 `ToolSpec` 表 + `list_tools_catalog()`
- `melo tools` → `emit_success`（复用 A0 契约，不改 output.rs 语义）
- 入口：全局 `--format json` / `--json`；无独立 `--json` 子 flag
- 文档：`docs/roadmap-agent-cli-mcp.md` 原则第 4 条

## 覆盖
- playback：status/play/pause/toggle/next/prev/stop
- queue：add/show/remove/move/clear/play + **queue.select 预留**（starts_server_audio=false）
- player：volume/mute/unmute/seek/mode.* + skip_next/skip_prev 预留
- library / playlist 主路径
- daemon：status/start/stop
- db.query：`danger_level=maintenance`，`local_only=true`
- meta：tools 自身

## 验证
```bash
cargo test -q --lib cli::tools_catalog::
cargo test -q --test cli_tools
cargo test -q --test cli_help
```

## A1 衔接
playback-semantic-parity 绑定 `queue select` / `player skip-*` CLI 时，保持 catalog 行字段；勿新建第二套 MCP 表。
