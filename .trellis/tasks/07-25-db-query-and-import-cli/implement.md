# db query/import — 执行计划
1. SQL 白名单解析器（sqlparser-rs）
2. CLI 子命令 + limit
3. import-beets 包装
4. 测试：注入拒绝、limit 生效、import 与脚本一致
## 验证
```bash
cargo test --test cli_db_query
pnpm qa
```
