# Smart 歌单真实 sync

## 状态
**planning · Wave1 · P1**

## 目标
去掉 phase1「sync no-op」；smart 歌单可按规则刷新成员，结果可解释，并发 Playlist 事件。

## In scope
- domain：按 smart 规则重算成员写库
- API/CLI：`sync` 返回变更统计（added/removed/unchanged）
- 静态歌单调用 sync 的明确错误或 no-op 语义
- 事件：变更后 publish
- 测试：规则样例

## Out of scope
- 完整 beets 查询兼容
- 分布式调度

## 验收
- [ ] smart sync 后成员与规则一致
- [ ] 响应非空话 no-op（除非 0 变更）
- [ ] CLI/HTTP/Web（若有按钮）一致
- [ ] 集成测试
