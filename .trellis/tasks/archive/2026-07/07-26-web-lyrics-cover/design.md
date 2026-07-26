# 设计：Web 歌词与真封面

## 1. 目标与决策
播放条与详情使用 **真实 artwork URL** 与可读歌词；失败降级为图标/空文案，**禁止长期只显示装饰图标却假装已接好 API**。  
后端已具备：
- `GET /api/library/songs/{id}/artwork`
- `GET /api/library/artwork/{owner_kind}/{owner_id}`
- `GET /api/library/songs/{id}/lyrics`（`song_lyrics`，含 plain/timed 等字段）
- 详情里可能已带 `lyrics` 文本字段（`DetailDrawer` 已只读展示 detail.lyrics）

## 2. 封面方案
- `CoverArt` 增加 `src?: string | null`（由 `song_id` 拼 URL：`${base}/api/library/songs/${id}/artwork`，经 `getBaseUrl()`）。
- 渲染：有 src 则 `<img alt="">` + `object-fit: contain`；`onError` → 回退 `Music2` 图标（**降级 UI，不是“未实现”**）。
- `PlayerBar` / `DetailDrawer` / 可选 `TrackRow` 共用同一组件。
- 不阻塞播放：图片异步；无封面 404 不弹全局错误。

## 3. 歌词方案
- 优先：详情已有 `lyrics` 则直接展示（现状）。
- 增强：需要 timed/LRC 时调 `GET .../lyrics`；有 `timed` 行则简易列表（高亮当前行可二期，一期可静态全文 + 可选按行）。
- PlayerBar 可加「词」按钮打开侧栏/抽屉，不打断 controls。
- 在线抓取（lrclib）由 `official-plugin-providers` 配置；本任务只消费 **已入库/已返回** 的词。

## 4. 缓存与错误
- 浏览器 HTTP 缓存依赖服务端 cache 头（若有 `cover_cache`）；前端不加复杂 Service Worker。
- 401/404/5xx：封面降级图标；歌词区「暂无歌词」或「加载失败可重试」。

## 5. 边界 / 非目标
- 不做在线供应商产品化（Wave3）。
- 不做 TUI 封面任务。
- 不改 stream/出声语义。
- 不做卡拉 OK 级滚动同步为硬性验收（可为增强）。

## 6. 风险
| 风险 | 缓解 |
|---|---|
| 跨 origin 图片 cookie | 同源/代理；baseURL 与 API 一致 |
| 大图撑破布局 | CSS max 尺寸 + contain |
| 每行 TrackRow 打 artwork | 列表可延后；PlayerBar/Detail 优先 |
| 与 detail.lyrics 双源 | 单一展示优先级：detail → lyrics API |
