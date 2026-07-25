# 库与歌单变更 WebSocket 广播

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §11（一期仅播放 WS）  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P2

## 目标
library/playlist 变更推送给多客户端（TUI/Web），避免轮询。

## 范围

### In scope
- 事件模型（scan done、playlist mutated…）
- WS 频道或统一 envelope
- TUI/Web 订阅

### Out of scope
- 强一致分布式多 daemon

## 验收草案
- [ ] 一客户端改歌单，另一订阅端收到事件
- [ ] 回归播放 WS 不受影响

## 可能涉及文件
- `src/api/ws.rs`
- `src/domain/* hooks`
- `tui/web clients`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
