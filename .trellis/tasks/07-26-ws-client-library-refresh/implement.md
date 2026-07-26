# 实施：库/歌单 WS 刷新

## 步骤
1. 读 `ws.rs` 与 web `api/ws.ts`，确认消息形状。
2. 缺口则后端补推；前端订阅读。
3. invalidate 键与 `library.ts`/`playlists` hooks 对齐。
4. 单测 mock 消息。
5. 手动：扫库看列表。

## 文件
- `apps/web/src/api/ws.ts` 及 query hooks
- 必要时 `src/api/ws.rs` / library service publish 点
