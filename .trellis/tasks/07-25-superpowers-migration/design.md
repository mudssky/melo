# Superpowers 迁移到 Trellis — 技术设计

## 迁移机制（无代码改动，纯文档/任务结构）

本任务不修改业务代码，只做 Superpowers → Trellis 的结构映射。

### 映射规则

1. **plan → child task**：每个 superpowers plan 对应一个 Trellis 子任务
2. **spec → PRD 来源**：design 文档作为子任务 PRD 的 `## 来源` 引用
3. **完成度判定**：不信任 plan checkbox，改用 `git log + tests/ + src/` 三重证据
4. **已完成**：status=completed + archive
5. **未完成**：保留 planning，PRD 标注缺口

### 状态戳机制

每个 superpowers plan 文件顶部插入：

```
> **Trellis status (YYYY-MM-DD):** <status> (archived as <task>)
> Source-of-truth for tracking has moved to `.trellis/tasks/`.
```

### 父子关系

父任务 `07-25-superpowers-migration` 不直接实现，只持有子任务树。
help-i18n 作为唯一 open 子任务保留在 active 区。

## 兼容性

- 不删除 `docs/superpowers/`（历史保留）
- 不改任何 `.rs` 代码
- Trellis task.json schema 不变

## 回滚

无需回滚——纯文档结构。若要撤销，删除 `.trellis/tasks/07-25-sp-*` 与 plan 状态戳即可。
