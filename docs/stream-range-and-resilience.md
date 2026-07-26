# Stream Range 与客户端韧性

## Range（服务端）

- 路径：`GET /api/library/songs/{id}/stream`
- 无 `Range` → **200** 整文件；有合法 `Range: bytes=` → **206** + `Content-Range` + `Accept-Ranges: bytes`
- 非法/无法满足 → **416**
- 单元：`src/api/library_stream/tests.rs`（`parse_byte_range*`）
- 未来：`?max_bitrate=` 预留（当前忽略，不实现转码）

## 客户端（local HTMLAudio）

- 文件：`apps/web/src/features/player/localAudio.ts`
- load error → 最多 3 次指数退避（200ms / 1s / 3s）
- 错误路径用 `Range: bytes=0-0` 探测：`401/403/404` **不**自动重试
- 仍失败：PlayerBar 显示错误条 +「重试」→ `retryLoad()`
- 好网路径：无额外延迟（仅 error 触发）
