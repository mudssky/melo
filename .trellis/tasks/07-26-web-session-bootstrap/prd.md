# Web 打开即恢复播放现场

## 状态
**planning · Wave1 · P1**

## 目标
浏览器打开/刷新后，队列、当前曲、模式与（remote 下）位置尽快与 daemon session 对齐，减少「空队列幻觉」。

## In scope
- 启动 bootstrap：status + 必要 queue 表示
- 与 `restore_last_session` 后端行为对齐（只消费，不改 schema 除非 bug）
- local 模式：恢复 current_song 元数据与队列，**不自动出声**（除非产品明确要，默认安静恢复）
- 空 session / 损坏 session 的空态文案

## Out of scope
- 多端实时协同编辑 queue
- 改 PlayerSession 表结构大迁移（仅 bugfix）

## 验收
- [ ] 有持久 session 时刷新 Web 能看到队列与当前曲
- [ ] 无 session 时空态清晰
- [ ] 不自动突然外放（默认）
- [ ] 测试覆盖 bootstrap 成功/空
