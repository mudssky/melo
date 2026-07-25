# Queue 持久化与会话恢复

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §14.2  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P1

## 目标
daemon 重启后恢复 queue、当前曲、进度与播放模式。

## 范围

### In scope
- 持久化 schema 与加载/保存时机
- 与 player session recovery 现有能力对齐
- 失败降级策略

### Out of scope
- 跨设备同步 queue
- 多用户 queue

## 验收草案
- [ ] 重启 daemon 后 queue 顺序与当前索引可恢复
- [ ] 损坏状态可 doctor/清理
- [ ] 集成测试覆盖崩溃重启场景

## 可能涉及文件
- `src/domain/player/*`
- `src/core/db/*`
- `tests/player_session*`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
