# 库与歌单变更 WS 广播 — 设计

## 目标
解除「一期 WS 只推播放」；向订阅方推送 library/playlist 变更。

## 频道
- 新 path：`/api/ws/library` 与 `/api/ws/playlists`
- 或复用 `/api/ws/tui` 加 `kind` 字段（推荐**独立 path**，解耦）

## 事件
- `scan_completed` { queued_count, source_label }
- `playlist_mutated` { name, kind, action: created|deleted|renamed|added|removed }
- `song_updated` { song_id }（未来 auto-tag 等）

## 实现
- 在 library/playlist service 关键操作后 `tx.send`
- 用 `tokio::sync::broadcast`（与现有 watch 区分主题）
- 无订阅方时零成本

## 降级
- Web/TUI 无订阅不影响 REST
- 旧 WS（播放）不受影响

## 非目标
- 多 daemon 同步
- 强一致
