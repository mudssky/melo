# Queue 持久化与会话恢复

## 状态
**planning / post-MVP · P1**

## 目标
daemon 重启后恢复 queue、当前索引、进度与播放模式，减少「一重启队列没了」。

## In scope
- 持久化介质（SQLite 表或 state 文件，design 二选一）
- 启动加载 / 变更防抖保存 / 崩溃安全
- 与现有 session recovery 对齐或合并
- 损坏状态清理与 doctor 提示

## Out of scope
- 多设备同步
- 浏览器侧 queue 权威

## 与 Web 关系
Web 遥控强依赖「刷新/重连后状态可恢复」；建议与 web-player-shell 同阶段。

## 验收
- [ ] kill -9 后重启 queue 顺序与 index 可恢复
- [ ] 集成测试
- [ ] 不破坏无持久化时的内存语义开关（可配置）
