# Notes · cli-playback-semantic-parity

## 交付
- CLI：`melo queue select <index>` → `POST /api/queue/select`
- CLI：`melo player skip-next` / `skip-prev` → 对应 API
- `ApiClient::{queue_select, skip_next, skip_prev}`
- catalog 文案去掉 A1 占位；`starts_server_audio=false` 保持
- 测：`tests/cli_playback_semantics.rs`（index 变化 + playback_state=paused）

## 语义
| 动作 | 改 queue | 改 current | 出声 |
|---|---|---|---|
| queue select | 否 | 是 | 否 |
| player skip-next/prev | 否 | 是 | 否 |
| next/prev/queue play | 视命令 | 是 | 是（未改） |

## 验证
```bash
cargo test -q --test cli_playback_semantics
cargo test -q --lib cli::tools_catalog::
cargo test -q --test cli_tools
cargo test -q --test cli_help
```

## 未改
- domain/player 语义
- OpenAPI path
- 顶层 next/prev
