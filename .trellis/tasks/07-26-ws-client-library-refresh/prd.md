# Web 订阅库/歌单变更自动刷新

## 状态
**planning · Wave1 · P1**

## 目标
扫库、改元数据、改歌单后，Web 列表/详情自动刷新，不必 F5。

## In scope
- 确认 WS 已推 `LibraryEvent`/`PlaylistEvent`（或等价 envelope）
- Web 订阅并 `queryClient.invalidateQueries` 对应 key
- 防抖，避免扫描过程刷爆
- 基础测试（mock WS 消息）

## Out of scope
- 重做 EventBus
- 离线缓存

## 验收
- [ ] 扫库完成后 Songs 列表更新（真机或集成）
- [ ] 歌单改名/增删后列表更新
- [ ] 扫描中 UI 不至于卡死（防抖）
