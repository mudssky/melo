# 封面原始 BLOB 存储

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §14.2、§13 一期忽略项  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
支持封面原始字节入库/缓存，而不仅是外部路径引用。

## 范围

### In scope
- 存储策略（db vs 文件缓存）
- 缩略图派生
- API 获取

### Out of scope
- 云对象存储多后端（可后续）

## 验收草案
- [ ] 无外部封面文件时仍可取图
- [ ] 体积与清理策略有测试/文档

## 可能涉及文件
- `src/domain/library/assets*`
- `db schema`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
