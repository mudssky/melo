# db query 与 import-beets CLI 包装

## 状态
**planning / post-MVP** — 不进入当前 MVP 实现。启动前须补 design.md + implement.md 并经确认。

## 来源
设计 §4（一期不做内建 import-beets/query/reset）  
父任务：`07-25-melo-post-mvp-roadmap`

## 优先级
P3

## 目标
评估并实现**安全**的 `melo db query` 与对 `scripts/beets_to_melo.py` 的 CLI 包装；**默认仍禁止 reset**。

## 范围

### In scope
- 只读 query 或强约束 DSL
- `melo db import-beets` 调用脚本的薄包装
- 危险操作二次确认

### Out of scope
- 无确认的 `db reset`
- 替代独立迁移脚本维护

## 验收草案
- [ ] query 无法执行任意 SQL 注入破坏
- [ ] import 包装与脚本测试一致
- [ ] 文档写清与一期原则的差异

## 可能涉及文件
- `src/cli/args.rs`
- `scripts/beets_to_melo.py`
- `tests`

## 备注
- MVP 验收**不依赖**本任务。  
- 实现时保持与现有 `ApiResponse` / daemon 边界兼容，除非 PRD 修订 breaking。  
- 创建日：2026-07-25
