# db query 与 import-beets CLI 包装 — 设计

## 目标
安全只读 query + 包装 `scripts/beets_to_melo.py`。

## query
- 强约束 DSL 或白名单 SQL（`SELECT ... FROM songs WHERE ...`）
- 禁止 DDL/DML；解析器拒绝非 select
- 限制返回行数

## import-beets
- `melo db import-beets --src <beets.db>`
- 内部调用脚本，捕获 exit code / 输出
- dry-run 支持

## 危险操作
- **不做** `db reset`（永远）
- vacuum/backup 已有，不变

## 非目标
- 取代脚本维护
- 任意 SQL
