# Auto-tag 与 MusicBrainz 匹配

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §1 定位、§14.2  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
可选自动标签与 MusicBrainz 匹配流水线（非 MVP 主路径）。

## 范围

### In scope
- 指纹/元数据查询流水线设计
- 人工确认 UX（CLI/TUI/Web 之一）
- 写回策略（标签/文件/库）

### Out of scope
- 无确认全自动覆盖用户文件（默认禁止）

## 验收草案
- [ ] 样例曲目可匹配并预览 diff
- [ ] 用户确认后写回
- [ ] 离线可跳过

## 可能涉及文件
- `src/domain/library/*`
- `新 provider 模块`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
