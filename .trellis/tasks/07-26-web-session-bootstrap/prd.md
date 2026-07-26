# Web 打开即恢复播放现场

## 状态
**planning · Wave1 · P1**

## 目标
打开/刷新 Web 后尽快对齐 daemon 的 queue、当前曲、模式与（remote）位置，减少空队列幻觉；local 默认安静恢复。

## In scope
- 启动 bootstrap：`GET /api/player/status` + 现有 WS
- 消费后端 `restore_last_session` 结果，不另造权威
- local 不自动出声；空/损坏 session 空态
- 测试成功/空/不自动 play

## Out of scope
- 多端协同编辑 queue
- PlayerSession 大迁移
- 改出声语义表

## 验收
- [ ] 有 session 时刷新能看到队列与当前曲
- [ ] 无 session 空态清晰
- [ ] 默认不自动外放
- [ ] 测试覆盖 bootstrap 成功/空
