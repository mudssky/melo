# TUI 封面艺术显示

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §12 增强项  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
TUI 显示当前曲/选中曲封面（终端图形能力范围内）。

## 范围

### In scope
- daemon 封面 API 消费
- 终端渲染策略（半块/六分色/外链降级）

### Out of scope
- 高保真图形终端专用协议全集

## 验收草案
- [ ] 有封面时可显示；无封面优雅降级
- [ ] 不影响键盘遥控性能

## 可能涉及文件
- `src/tui/ui/*`
- `src/api/library artwork`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
