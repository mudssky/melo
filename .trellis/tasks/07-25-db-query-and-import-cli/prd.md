# db query 与 import-beets CLI 包装

## 状态
**planning / post-MVP · P3**

## 目标
安全只读 query + 对 `scripts/beets_to_melo.py` 的薄包装。

## In scope
- 强约束 DSL 或只读 SQL 白名单
- `melo db import-beets` → 脚本
- 危险操作确认

## Out of scope
- 无确认 `db reset`
- 取代脚本维护

## 验收
- [ ] 无法注入破坏性 SQL
- [ ] import 与脚本测试一致
