# Superpowers 迁移到 Trellis — 执行计划

## 已完成项（上一轮已执行）

- [x] 创建父任务 `07-25-superpowers-migration`
- [x] 创建 10 个子任务（9 completed + 1 open）
- [x] 每个子任务写 prd.md（来源/范围/证据）
- [x] 9 个已完成子任务 archive 到 `archive/2026-07/`
- [x] superpowers plans 全部盖 Trellis 状态戳
- [x] 新增 `docs/superpowers/README.md` 索引

## 剩余项

- [x] 父任务 design.md / implement.md（本文件）
- [ ] help-i18n design.md / implement.md（待该任务启动时补）

## 无代码验证

本任务无代码改动，验证 = 检查任务树结构：

```bash
python3 ./.trellis/scripts/task.py list
python3 ./.trellis/scripts/task.py list-archive
```

预期：
- active: superpowers-migration (9/10 done) + sp-help-i18n
- archive/2026-07: 9 个 sp-* 任务
