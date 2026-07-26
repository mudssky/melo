# CLI 会话与曲目内容面

## 状态
**planning · Wave A1 · P1**

## 目标
把已有 `ApiClient::bootstrap` / `track_content` 等会话与内容能力暴露为 CLI，服务 Agent 恢复现场与读歌词/封面元数据。

## In scope
- `melo bootstrap` 或 `melo session show`（名称 design 定）→ bootstrap snapshot
- `melo track content --song-id`（或 `library content`）→ TrackContentSnapshot
- 统一 JSON 输出
- 文档/catalog 条目
- 与 Web session-bootstrap / lyrics-cover **语义对齐、实现不重复 UI**

## Out of scope
- Web 首屏逻辑
- 改 session 持久化格式

## 依赖
- A0 输出契约
- 现有 HTTP：`/api/...` bootstrap 与 tracks content（client 已有方法）

## 验收
- [ ] CLI 可打印 bootstrap JSON 含 queue/模式等关键字段
- [ ] CLI 可按 song_id 取 content JSON
- [ ] 失败 envelope 符合 A0
