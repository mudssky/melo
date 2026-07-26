# 出声与播放语义（Melo）

> 与 `src/cli/tools_catalog.rs` 的 `starts_server_audio` / `mutates_queue` 对齐。  
> 运行时校验：`melo tools --format json | jq '.tools[] | select(.name=="…")'`

## 总原则

- **HTTP/OpenAPI 权威**；CLI 与 MCP 不得发明第二套语义。
- Agent 默认 **保守**：除非用户明确要求播放，优先 `starts_server_audio=false`。
- 「点歌 / 预览选中」≠「出声」；选中用 **select/skip**，出声用 **play/next/prev/queue.play**。

## 语义表（主路径）

| 动作（CLI） | catalog `name` | 改 queue 列表 | 改 current | 出声 `starts_server_audio` |
|---|---|---|---|---|
| `melo status` | `status` | 否 | 否 | 否 |
| `melo play` | `play` | 否* | 可能 | **是** |
| `melo pause` | `pause` | 否 | 否 | 否（停声） |
| `melo toggle` | `toggle` | 否 | 否 | 视状态 |
| `melo next` | `next` | 否 | 是 | **是** |
| `melo prev` | `prev` | 否 | 是 | **是** |
| `melo stop` | `stop` | 否 | 否 | 否（停） |
| `melo queue show` | `queue.show` | 否 | 否 | 否 |
| `melo queue add …` | `queue.add` | **是** | 否 | 否 |
| `melo queue select <i>` | `queue.select` | 否 | **是** | **否** |
| `melo queue play …` | `queue.play` | 视实现 | 是 | **是** |
| `melo player skip-next` | `player.skip_next` | 否 | **是** | **否** |
| `melo player skip-prev` | `player.skip_prev` | 否 | **是** | **否** |
| `melo bootstrap` | `bootstrap` | 否 | 否 | 否 |
| `melo track content --song-id` | `track.content` | 否 | 否 | 否 |
| `melo library scan` | `library.scan` | 否 | 否 | 否（可起 runtime task） |
| `melo library search/list/show` | `library.*` | 否 | 否 | 否 |
| `melo tasks show\|wait` | `tasks.*` | 否 | 否 | 否 |
| `melo watch` | `watch` | 否 | 否 | 否（长连接） |

\*play 不追加队列项，但会驱动播放器发声。

## 反例

```bash
# 错：想静默切到队列第 3 首却出声
melo next
melo next
melo next

# 对：
melo queue select 2 --format json   # 0-based index 以 API/help 为准
```

```bash
# 错：用 SQL 拼「当前播放现场」
melo db query "SELECT * FROM songs LIMIT 1"

# 对：
melo bootstrap --format json
melo status --format json
```

## MCP 同名

MCP tool 名与 catalog **相同**（含点号），例如 `queue.select`、`player.skip_next`。  
description 字符串含 `starts_server_audio=true|false`，调用前必读。
