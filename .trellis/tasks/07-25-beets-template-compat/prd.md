# Beets 模板语法完整兼容

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §14.2、organize 模板  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
organize 等模板路径完整兼容 beets 模板语法（或明确子集+差异表）。

## 范围

### In scope
- 模板兼容层或转译
- 与 MiniJinja 现状的共存策略

### Out of scope
- 任意 Jinja 扩展无限兼容承诺（需写清边界）

## 验收草案
- [ ] 兼容性文档
- [ ] 样例 beets 路径模板可生成相同目标路径

## 可能涉及文件
- `src/domain/library/template*`
- `organize`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
