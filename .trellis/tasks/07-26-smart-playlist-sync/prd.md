# Smart 歌单真实 sync

## 状态
**planning · Wave1 · P1**

## 目标
去掉 phase1「sync no-op」；smart 按规则刷新成员，结果可解释，并推送 Playlist 事件。

## In scope
- domain：`sync_smart` 重算/物化成员
- API/CLI：返回 added/removed/total；静态名明确错误
- 事件 publish
- 测试与 Web 同步按钮
- OpenAPI 更新

## Out of scope
- 完整 beets 查询兼容
- 分布式调度
- 手改 smart 成员当静态用

## 验收
- [ ] smart sync 后成员与规则一致
- [ ] 响应非「功能未实现」；0 变更才是 unchanged
- [ ] CLI/HTTP/Web 一致
- [ ] 集成测试通过
