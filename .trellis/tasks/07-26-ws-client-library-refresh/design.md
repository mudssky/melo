# 设计：库/歌单 WS 刷新

## 后端
- `src/domain/events.rs`：`LibraryEvent` / `PlaylistEvent`
- `src/api/ws.rs`：广播桥

## 前端
- 扩展现有 WS 客户端：解析非 player 消息
- 映射：
  - ScanCompleted / SongUpdated → `library` queries
  - Playlist* → `playlists` queries
- 防抖 300–500ms 合并 invalidate

## 若事件未进当前 WS 协议
本任务允许小补后端：把事件挂到已有 WS 通道；保持 envelope 风格一致。
