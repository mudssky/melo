# Beets 查询语法完整兼容

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §14.2  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
smart playlist / library search 完整兼容 beets 查询语法。

## 范围

### In scope
- 语法覆盖矩阵与兼容层
- 对现有 smart query 的迁移

### Out of scope
- beets 插件生态二进制兼容

## 验收草案
- [ ] 兼容矩阵文档 + 解析测试
- [ ] 代表性 beets 查询可运行

## 可能涉及文件
- `src/domain/library/query*`
- `src/domain/playlist/*`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
