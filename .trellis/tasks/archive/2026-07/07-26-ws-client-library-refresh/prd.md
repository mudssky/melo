# Web 订阅库/歌单变更自动刷新

## 状态
**planning · Wave1 · P1**

## 目标
扫库、改元数据、改歌单后，Web 列表/详情经 EventBus→WS 自动刷新，不必 F5。

## In scope
- 订阅已有 `/api/ws/library` 与 `/api/ws/playlists`
- `queryClient.invalidateQueries` 映射 + 300–500ms 防抖
- 缺口处补后端 publish
- mock WS 测试

## Out of scope
- 重做 EventBus
- 离线缓存
- 用进度 tick 刷列表

## 验收
- [ ] 扫库完成后 Songs 列表更新
- [ ] 歌单改名/增删后列表更新
- [ ] 扫描中防抖，UI 不卡死
- [ ] 基础 mock 测试
